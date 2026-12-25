#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 03:54:12.017608
Revised: 2026/12/25 19:50:20.916006

The app's sign-in, past the password check (users/credentials.py): who may
sign in, what the password alone gets, and what happens once signed in.

An account with an authenticator gets a ``code`` challenge instead of a token
(users/login_challenge.py), and one with a role but no authenticator an
``enrol`` challenge that opens only the set-up. Only the last step, whichever
it is, signs in (``finish``): it cancels a pending deletion and records the
login, so the password alone changes nothing on such an account.

Authenticator codes count against the account's code budget
(users/security.py, ``authenticator_code_subject``), shared with the admin
panel since both guess at one secret: per (account, IP) and per account
across addresses, each a hard cap answered 429. A wrong code is answered like
a wrong password (note_login_failure); a right code whose time step was
already used costs nothing (refund_guess) but still doesn't pass.
"""

import logging
from dataclasses import dataclass

from fastapi import HTTPException, status
from fastapi.responses import JSONResponse
from sqlalchemy.orm import Session

from ..models import LoginEvent, User, utcnow
from ..site_settings import get_site_settings
from . import accounts, authenticator, login_challenge
from .admin_accounts import has_role
from .auth import create_access_token
from .credentials import WRONG_CREDENTIALS_DETAIL, lock_unchanged
from .security import (
    Guess,
    authenticator_code_subject,
    check_guess_allowed,
    note_login_failure,
    note_login_success,
    refund_guess,
)

_log = logging.getLogger(__name__)

WRONG_CODE = "Wrong authenticator code"
CODE_REQUIRED = "code_required"
AUTHENTICATOR_REQUIRED = "authenticator_required"


def past_confirmation_grace(user: User, db: Session) -> bool:
    if user.email_confirmed:
        return False
    return (utcnow() - user.created_at).days >= get_site_settings(db).email_confirmation_grace_days


def require_may_sign_in(user: User, db: Session) -> None:
    """403 for a banned account, and for one whose e-mail confirmation grace
    has run out: a distinct, machine-checkable detail, so the app routes to the
    confirm-email screen instead of a dead end (users/email_confirmation.py)."""
    if user.banned:
        raise HTTPException(status_code=status.HTTP_403_FORBIDDEN, detail="This account has been banned")
    if past_confirmation_grace(user, db):
        raise HTTPException(status_code=status.HTTP_403_FORBIDDEN, detail="email_not_confirmed")


def _challenge(status_code: int, detail: str, token: str) -> JSONResponse:
    return JSONResponse({"detail": detail, "challenge": token}, status_code=status_code)


def after_password(user: User, db: Session) -> str | JSONResponse:
    """What a right password gets: an access token, or the challenge of the
    step still missing."""
    require_may_sign_in(user, db)
    if authenticator.is_enabled(db, user.id):
        _log.info("sign-in of user id=%s waits for its authenticator code", user.id)
        token = login_challenge.issue(db, user, login_challenge.STAGE_CODE)
        return _challenge(status.HTTP_401_UNAUTHORIZED, CODE_REQUIRED, token)
    if has_role(db, user.id):
        _log.warning("sign-in of user id=%s (a role, no authenticator) must set one up first", user.id)
        token = login_challenge.issue(db, user, login_challenge.STAGE_ENROL)
        return _challenge(status.HTTP_403_FORBIDDEN, AUTHENTICATOR_REQUIRED, token)
    return finish(user, db)


def finish(user: User, db: Session, refused_detail: str = WRONG_CREDENTIALS_DETAIL) -> str:
    """Sign ``user`` in: an access token. Logging back in during a deletion's
    grace period is itself the signal the owner wants to keep the account (no
    separate confirmation, see accounts.cancel_deletion).

    401 ``refused_detail`` when the password changed since it was checked. The
    token is made while the row is still held, so a password change that comes
    after is dated after it and ends it (see get_current_user)."""
    lock_unchanged(user, db, refused_detail)
    token = create_access_token(user.id)
    if user.deletion_requested_at is not None:
        accounts.cancel_deletion(user, db)
    now = utcnow()
    user.last_active_at = now
    # the single record of this login; counts/last-login are derived from it
    db.add(LoginEvent(user_id=user.id, created_at=now))
    db.commit()
    return token


@dataclass(frozen=True)
class CodeAttempt:
    """An authenticator code someone typed: from where, what a wrong one is
    answered with (400 on signed-in routes: a 401 there signs the app out),
    and whether a recovery code also counts (the sign-in's code step only)."""

    code: str
    ip: str
    refused_status: int = status.HTTP_400_BAD_REQUEST
    recovery: bool = False


def _check(db: Session, user: User, attempt: CodeAttempt) -> tuple[authenticator.CodeCheck, int | None]:
    if attempt.recovery:
        return authenticator.check_sign_in_code(db, user.id, attempt.code)
    return authenticator.check_code(db, user.id, attempt.code), None


def require_code(db: Session, user: User, attempt: CodeAttempt) -> None:
    """Accept ``attempt`` for ``user``, else raise ``attempt.refused_status``
    with WRONG_CODE, or 429 once the account's code budget is spent."""
    subject = authenticator_code_subject(user.id)
    guess = check_guess_allowed(subject, attempt.ip)
    checked, left = _check(db, user, attempt)
    if checked is authenticator.CodeCheck.ACCEPTED:
        note_login_success(subject, attempt.ip)
        if left is not None:
            _log.warning("user id=%s used a recovery code ip=%s; %d left", user.id, attempt.ip, left)
        return
    _log.warning("authenticator code of user id=%s refused (%s) ip=%s", user.id, checked.value, attempt.ip)
    if checked is authenticator.CodeCheck.REUSED:
        refund_guess(guess)  # it proves the secret: costs nothing, but doesn't pass twice
    else:
        note_login_failure(subject, db)
    raise HTTPException(status_code=attempt.refused_status, detail=WRONG_CODE)


def finish_set_up(db: Session, user_id: int, guess: Guess, *, code: str) -> list[str] | authenticator.SetUpRefused:
    """Turn the account's pending authenticator on with ``code``: the recovery
    codes, or the refusal. ``guess`` is the one guess the caller counted
    (reserve_guess or check_guess_allowed), settled here: a set-up that had
    nothing to open gives it back, a wrong code keeps it (a failed guess), a
    right one clears the account's failures."""
    result = authenticator.finish(db, user_id, code)
    if result is authenticator.SetUpRefused.RESTART:  # nothing pending, or it no longer opens: no guess was checked
        refund_guess(guess)
    elif result is authenticator.SetUpRefused.WRONG:
        note_login_failure(guess.subject, db)
    else:
        note_login_success(guess.subject, guess.ip)
    return result
