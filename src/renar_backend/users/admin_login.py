#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/30 22:12:15.764624
Revised: 2026/12/09 09:52:23.910606

Checking what someone types on the admin sign-in and enrolment pages.

Only renar accounts with a role sign in. A password hash is always checked
(the account's, or a decoy one when the username has no role), so the
response time tells neither which accounts exist nor which have a role.

An account's authenticator code is refused when its time step isn't newer
than the last one used (``admin_accounts.totp_last_step``, updated under a
row lock, so two sign-ins with one code can't both pass, also across a
restart).

Signing in takes two steps. The password comes first (check_password): an
account with an authenticator then gets a short ``code`` session that opens
only the code step (check_code); one without signs in with the password alone
and has to set one up (users/admin_enrol.py).
"""

import enum
import logging
import time
from dataclasses import dataclass

import pyotp
from sqlalchemy import select
from sqlalchemy.orm import Session

from ..models import AdminAccount, User
from . import admin_crypto, admin_recovery
from .admin_accounts import secret_key
from .admin_session import STAGE_CODE, STAGE_ENROL, STAGE_FULL, same_secret
from .auth import verify_password
from .credentials import decoy_hash

_log = logging.getLogger(__name__)

_TOTP_STEP = 30


@dataclass(frozen=True)
class SignIn:
    """A sign-in step that passed: a password that now needs the code
    (``code``), one whose account must set up its authenticator (``enrol``),
    or a code that opens the panel (``full``)."""

    user_id: int
    username: str
    stage: str
    recovery_left: int | None = None  # set when a recovery code was spent


def _now(now: float | None) -> float:
    return time.time() if now is None else now


def _clean_code(code: str) -> str | None:
    code = code.replace(" ", "")
    return code if len(code) == 6 and code.isascii() and code.isdigit() else None


def matching_step(secret: str, code: str, now: float | None = None) -> int | None:
    """The time step (current ±1) whose TOTP for ``secret`` equals ``code``."""
    cleaned = _clean_code(code)
    if cleaned is None:
        return None
    totp = pyotp.TOTP(secret)
    current = int(_now(now) // _TOTP_STEP)
    for step in (current, current - 1, current + 1):
        if same_secret(totp.at(step * _TOTP_STEP), cleaned):
            return step
    return None


def account_with_role(db: Session, username: str) -> tuple[User, AdminAccount] | None:
    row = db.execute(
        select(User, AdminAccount).join(AdminAccount, AdminAccount.user_id == User.id).where(User.username == username)
    ).first()
    return None if row is None else (row[0], row[1])


def _may_sign_in(user: User) -> bool:
    return not user.banned and user.deletion_requested_at is None


class CodeCheck(enum.Enum):
    """What an authenticator code turned out to be."""

    ACCEPTED = "accepted"
    WRONG = "wrong"
    REUSED = "reused"  # right, but its time step was already used


def check_authenticator_code(db: Session, account: AdminAccount, code: str, *, now: float | None = None) -> CodeCheck:
    """Accept ``code`` for ``account`` once: locks the row, checks the step is
    newer than the last used one and records it. Commits."""
    locked = db.get(AdminAccount, account.user_id, with_for_update=True, populate_existing=True)
    if locked is None or locked.totp_secret_enc is None:
        db.rollback()
        return CodeCheck.WRONG
    secret = admin_crypto.decrypt(secret_key(db), locked.user_id, locked.totp_secret_enc)
    step = matching_step(secret, code, now)
    if step is None:
        db.rollback()
        return CodeCheck.WRONG
    if locked.totp_last_step is not None and step <= locked.totp_last_step:
        db.rollback()
        _log.warning("admin code refused for user id=%s: authenticator code reused", locked.user_id)
        return CodeCheck.REUSED
    locked.totp_last_step = step
    db.commit()
    return CodeCheck.ACCEPTED


def use_authenticator_code(db: Session, account: AdminAccount, code: str, *, now: float | None = None) -> bool:
    """check_authenticator_code, for a caller that treats a reused code as a wrong one."""
    return check_authenticator_code(db, account, code, now=now) is CodeCheck.ACCEPTED


def check_password(db: Session, username: str, password: str) -> SignIn | None:
    """The first step: whom this username and password sign in, if anyone,
    and whether they need the code next or must set up an authenticator."""
    found = account_with_role(db, username)
    password_ok = verify_password(password, found[0].password_hash if found else decoy_hash())
    if found is None or not password_ok or not _may_sign_in(found[0]):
        return None
    user, account = found
    stage = STAGE_ENROL if account.totp_secret_enc is None else STAGE_CODE
    return SignIn(user_id=user.id, username=user.username, stage=stage)


def check_code(db: Session, user_id: int, code: str, *, now: float | None = None) -> SignIn | CodeCheck:
    """The second step: an authenticator code (or one recovery code) for the
    account that passed check_password. Refused: CodeCheck.WRONG, or
    CodeCheck.REUSED for a right authenticator code whose time step was used."""
    user, account = db.get(User, user_id), db.get(AdminAccount, user_id)
    if user is None or account is None or account.totp_secret_enc is None or not _may_sign_in(user):
        return CodeCheck.WRONG
    if admin_recovery.looks_like_recovery_code(code):
        left = admin_recovery.use_code(db, user.id, code)
        if left is None:
            return CodeCheck.WRONG
        return SignIn(user_id=user.id, username=user.username, stage=STAGE_FULL, recovery_left=left)
    checked = check_authenticator_code(db, account, code, now=now)
    if checked is not CodeCheck.ACCEPTED:
        return checked
    return SignIn(user_id=user.id, username=user.username, stage=STAGE_FULL)
