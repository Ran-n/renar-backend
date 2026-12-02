#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/30 22:12:15.764624
Revised: 2026/12/01 10:28:42.571335

Checking what someone types on the admin sign-in and enrolment pages.

Only renar accounts with a role sign in. A password hash is always checked
(the account's, or a decoy one when the username has no role), so the
response time tells neither which accounts exist nor which have a role.

An account's authenticator code is refused when its time step isn't newer
than the last one used (``admin_accounts.totp_last_step``, updated under a
row lock, so two sign-ins with one code can't both pass, also across a
restart).

An account without an authenticator signs in with username and password
alone and then has to set one up (users/admin_enrol.py).
"""

import logging
import time
from dataclasses import dataclass

import pyotp
from sqlalchemy import select
from sqlalchemy.orm import Session

from ..models import AdminAccount, User
from . import admin_crypto, admin_recovery
from .admin_accounts import secret_key
from .admin_session import STAGE_ENROL, STAGE_FULL, same_secret
from .auth import verify_password
from .credentials import decoy_hash

_log = logging.getLogger(__name__)

_TOTP_STEP = 30


@dataclass(frozen=True)
class SignIn:
    """A sign-in that passed: an account with its code (``full``), or one
    that must set up its authenticator (``enrol``)."""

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


def use_authenticator_code(db: Session, account: AdminAccount, code: str, now: float | None = None) -> bool:
    """Accept ``code`` for ``account`` once: locks the row, checks the step is
    newer than the last used one and records it. Commits."""
    locked = db.get(AdminAccount, account.user_id, with_for_update=True, populate_existing=True)
    if locked is None or locked.totp_secret_enc is None:
        db.rollback()
        return False
    secret = admin_crypto.decrypt(secret_key(db), locked.user_id, locked.totp_secret_enc)
    step = matching_step(secret, code, now)
    if step is None or (locked.totp_last_step is not None and step <= locked.totp_last_step):
        db.rollback()
        if step is not None:
            _log.warning("admin login refused for user id=%s: authenticator code reused", locked.user_id)
        return False
    locked.totp_last_step = step
    db.commit()
    return True


def _second_factor(db: Session, user: User, account: AdminAccount, code: str, now: float | None) -> SignIn | None:
    """An enrolled account's sign-in by authenticator code, or by recovery code."""
    if admin_recovery.looks_like_recovery_code(code):
        left = admin_recovery.use_code(db, user.id, code)
        if left is None:
            return None
        return SignIn(user_id=user.id, username=user.username, stage=STAGE_FULL, recovery_left=left)
    if not use_authenticator_code(db, account, code, now):
        return None
    return SignIn(user_id=user.id, username=user.username, stage=STAGE_FULL)


def check_login(db: Session, username: str, password: str, code: str, now: float | None = None) -> SignIn | None:
    """Who these credentials sign in, if anyone."""
    found = account_with_role(db, username)
    password_ok = verify_password(password, found[0].password_hash if found else decoy_hash())
    if found is None or not password_ok or not _may_sign_in(found[0]):
        return None
    user, account = found
    if account.totp_secret_enc is None:
        return SignIn(user_id=user.id, username=user.username, stage=STAGE_ENROL)
    return _second_factor(db, user, account, code, now)
