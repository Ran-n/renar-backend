#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 03:55:10.819043
Revised: 2026/12/25 19:50:20.618447

The app's authenticator routes: the sign-in's code step, setting one up, and
managing it while signed in (users/authenticator.py, users/sign_in.py).

The set-up routes (begin, confirm) take either a signed-in user's access token
or an ``enrol`` challenge: an account with a role and no authenticator yet,
which /auth/login sent here instead of giving it a token. Confirming with a
challenge finishes that sign-in. Everything else takes the access token only.
With an access token begin also asks for the account's password, so a stolen
token alone can't put someone else's authenticator on the account.

A wrong code or password on a signed-in route is answered 400, never 401: the app reads a
401 as an ended session and signs out.
"""

import logging

from fastapi import APIRouter, Depends, HTTPException, Request, Response, status
from sqlalchemy.orm import Session

from ..database import get_db
from ..models import User
from ..schemas import (
    AuthenticatorCode,
    AuthenticatorConfirmed,
    AuthenticatorSecret,
    AuthenticatorStatus,
    LoginCodeRequest,
    RecoveryCodes,
    SetUpBegin,
    Token,
)
from ..users import authenticator, login_challenge, recovery_codes, sign_in
from ..users.admin_accounts import has_role
from ..users.auth import get_current_user, oauth2_scheme
from ..users.credentials import require_current_password
from ..users.security import authenticator_code_subject, check_guess_allowed, client_ip

_log = logging.getLogger(__name__)

router = APIRouter(prefix="/auth", tags=["auth"])

ALREADY_ON = "An authenticator is already on for this account"
START_AGAIN = "Start the authenticator set-up again"
NONE_ON = "This account has no authenticator"
ROLE_KEEPS_IT = "An account with a role must keep its authenticator"


@router.post("/login/code", response_model=Token)
def login_code(data: LoginCodeRequest, request: Request, db: Session = Depends(get_db)):
    """The sign-in's second step: the ``code`` challenge /auth/login answered
    with, and an authenticator code or one recovery code."""
    user = login_challenge.read(db, data.challenge, login_challenge.STAGE_CODE)
    sign_in.require_may_sign_in(user, db)
    attempt = sign_in.CodeAttempt(data.code, client_ip(request), refused_status=401, recovery=True)
    sign_in.require_code(db, user, attempt)
    login_challenge.consume(data.challenge)  # spent: a second sign-in with it answers "expired"
    return Token(access_token=sign_in.finish(user, db, login_challenge.EXPIRED))


def _set_up_caller(token: str = Depends(oauth2_scheme), db: Session = Depends(get_db)) -> tuple[User, bool]:
    """Who is setting up an authenticator, and whether through an ``enrol``
    challenge (else a signed-in user's access token)."""
    if not login_challenge.is_challenge(token):
        return get_current_user(token, db), False
    user = login_challenge.read(db, token, login_challenge.STAGE_ENROL)
    sign_in.require_may_sign_in(user, db)
    return user, True


@router.post("/authenticator/begin", response_model=AuthenticatorSecret)
def begin_set_up(
    request: Request,
    data: SetUpBegin | None = None,
    caller: tuple[User, bool] = Depends(_set_up_caller),
    db: Session = Depends(get_db),
):
    """A new secret to set up, shown once; nothing changes until a code from
    it confirms it. A signed-in caller proves the password first; confirm
    needs no more, since only the secret made here can be confirmed."""
    user, through_challenge = caller
    if authenticator.is_enabled(db, user.id):
        raise HTTPException(status_code=status.HTTP_409_CONFLICT, detail=ALREADY_ON)
    if not through_challenge:
        password = data.current_password if data else ""
        require_current_password(user, password, client_ip(request), refused_status=status.HTTP_400_BAD_REQUEST)
    secret = authenticator.begin(db, user.id)
    return AuthenticatorSecret(secret=secret, otpauth_uri=authenticator.provisioning_uri(secret, user.username))


@router.post("/authenticator/confirm", response_model=AuthenticatorConfirmed, response_model_exclude_none=True)
def confirm_set_up(
    data: AuthenticatorCode,
    request: Request,
    caller: tuple[User, bool] = Depends(_set_up_caller),
    db: Session = Depends(get_db),
):
    """Turn the secret begin made on with a code from it: the ten recovery
    codes, shown once, and a token when this finishes a sign-in."""
    user, through_challenge = caller
    codes = _finish_set_up(db, user, sign_in.CodeAttempt(data.code, client_ip(request)))
    if not through_challenge:
        return AuthenticatorConfirmed(recovery_codes=codes)
    token = Token(access_token=sign_in.finish(user, db, login_challenge.EXPIRED))
    return AuthenticatorConfirmed(recovery_codes=codes, **token.model_dump())


def _finish_set_up(db: Session, user: User, attempt: sign_in.CodeAttempt) -> list[str]:
    """finish, with the account's code budget (sign_in.finish_set_up): a wrong
    code counts like a wrong authenticator code anywhere else."""
    guess = check_guess_allowed(authenticator_code_subject(user.id), attempt.ip)
    result = sign_in.finish_set_up(db, user.id, guess, code=attempt.code)
    if result is authenticator.SetUpRefused.RESTART:
        raise HTTPException(status_code=status.HTTP_400_BAD_REQUEST, detail=START_AGAIN)
    if result is authenticator.SetUpRefused.WRONG:
        _log.warning("authenticator set-up code of user id=%s refused ip=%s", user.id, attempt.ip)
        raise HTTPException(status_code=status.HTTP_400_BAD_REQUEST, detail=sign_in.WRONG_CODE)
    return result


@router.get("/authenticator", response_model=AuthenticatorStatus)
def authenticator_status(user: User = Depends(get_current_user), db: Session = Depends(get_db)):
    return AuthenticatorStatus(
        enabled=authenticator.is_enabled(db, user.id),
        required=has_role(db, user.id),
        recovery_codes_left=recovery_codes.codes_left(db, user.id),
    )


def _require_enabled(db: Session, user: User) -> None:
    if not authenticator.is_enabled(db, user.id):
        raise HTTPException(status_code=status.HTTP_400_BAD_REQUEST, detail=NONE_ON)


@router.post("/authenticator/recovery-codes", response_model=RecoveryCodes)
def new_recovery_codes(
    data: AuthenticatorCode, request: Request, user: User = Depends(get_current_user), db: Session = Depends(get_db)
):
    """Ten new recovery codes for a current authenticator code; the old ones stop working."""
    _require_enabled(db, user)
    sign_in.require_code(db, user, sign_in.CodeAttempt(data.code, client_ip(request)))
    return RecoveryCodes(recovery_codes=recovery_codes.replace_codes(db, user.id))


@router.post("/authenticator/disable", status_code=status.HTTP_204_NO_CONTENT)
def disable(
    data: AuthenticatorCode, request: Request, user: User = Depends(get_current_user), db: Session = Depends(get_db)
):
    """Turn the authenticator off with a current code; refused for an account with a role."""
    _require_enabled(db, user)
    if has_role(db, user.id):
        raise HTTPException(status_code=status.HTTP_409_CONFLICT, detail=ROLE_KEEPS_IT)
    sign_in.require_code(db, user, sign_in.CodeAttempt(data.code, client_ip(request)))
    authenticator.clear(db, user.id)
    _log.warning("user id=%s turned the authenticator off", user.id)
    return Response(status_code=status.HTTP_204_NO_CONTENT)
