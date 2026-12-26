#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 03:52:29.006461
Revised: 2026/12/26 00:42:09.310358

An account's authenticator: setting it up, checking its codes and clearing
it. One per account, shared by the app's sign-in
(routers/auth_authenticator.py) and the admin panel's (routers/admin/), so
setting it up in either place covers both.

A code is refused when its time step isn't newer than the last one used
(``user_authenticators.last_step``, updated under a row lock), so two sign-ins
with one code can't both pass, also across a restart.

Set-up keeps the new secret, sealed for the account (users/admin_crypto.py),
in ``pending_secret_enc`` until a code proves the authenticator app has it;
only then does it become ``secret_enc``. The row is only ever cleared, never
deleted, so ``version`` (bumped whenever the secret changes, which ends every
panel session signed under the old one) only goes up.
Its recovery codes are in users/recovery_codes.py.
"""

import enum
import logging
import time

import pyotp
from sqlalchemy import select
from sqlalchemy.dialects.postgresql import insert
from sqlalchemy.orm import Session

from ..models import User, UserAuthenticator
from . import admin_crypto, admin_devices, recovery_codes
from .admin_accounts import AdminAccountError, secret_key
from .admin_session import same_secret
from .username_key import username_key

_log = logging.getLogger(__name__)

_TOTP_STEP = 30


class CodeCheck(enum.Enum):
    """What an authenticator code turned out to be."""

    ACCEPTED = "accepted"
    WRONG = "wrong"
    REUSED = "reused"  # right, but its time step was already used


class SetUpRefused(enum.Enum):
    """Why a set-up code didn't turn the authenticator on."""

    WRONG = "wrong"  # not a code of the pending secret
    RESTART = "restart"  # no pending secret, or it no longer opens


# ---------------------------------------------------------------- codes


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


def current_code(secret: str, now: float | None = None) -> str:
    """The code ``secret`` shows now (for the test server's shortcuts)."""
    return pyotp.TOTP(secret).at(int(_now(now)))


def provisioning_uri(secret: str, username: str) -> str:
    """The ``otpauth://`` link an authenticator app reads from a QR code."""
    return pyotp.TOTP(secret).provisioning_uri(name=username, issuer_name="renar")


def _locked(db: Session, user_id: int) -> UserAuthenticator | None:
    return db.get(UserAuthenticator, user_id, with_for_update=True, populate_existing=True)


def is_enabled(db: Session, user_id: int) -> bool:
    """Whether ``user_id`` has an authenticator turned on."""
    stmt = select(UserAuthenticator.user_id).where(
        UserAuthenticator.user_id == user_id, UserAuthenticator.secret_enc.is_not(None)
    )
    return db.scalar(stmt) is not None


def check_code(db: Session, user_id: int, code: str, *, now: float | None = None) -> CodeCheck:
    """Accept an authenticator code for ``user_id`` once: locks the row, checks
    the step is newer than the last used one and records it. Commits."""
    locked = _locked(db, user_id)
    if locked is None or locked.secret_enc is None:
        db.rollback()
        return CodeCheck.WRONG
    step = matching_step(admin_crypto.decrypt(secret_key(db), user_id, locked.secret_enc), code, now)
    if step is None:
        db.rollback()
        return CodeCheck.WRONG
    if locked.last_step is not None and step <= locked.last_step:
        db.rollback()
        _log.warning("authenticator code refused for user id=%s: its time step was already used", user_id)
        return CodeCheck.REUSED
    locked.last_step = step
    db.commit()
    return CodeCheck.ACCEPTED


def check_sign_in_code(
    db: Session, user_id: int, code: str, *, now: float | None = None
) -> tuple[CodeCheck, int | None]:
    """A sign-in's second step: an authenticator code or one recovery code.
    Returns the check and, when a recovery code was spent, how many are left."""
    if not is_enabled(db, user_id):
        return CodeCheck.WRONG, None
    if recovery_codes.looks_like_recovery_code(code):
        left = recovery_codes.use_code(db, user_id, code)
        return (CodeCheck.WRONG, None) if left is None else (CodeCheck.ACCEPTED, left)
    return check_code(db, user_id, code, now=now), None


# ---------------------------------------------------------------- set-up


def _row_for_update(db: Session, user_id: int) -> UserAuthenticator:
    """``user_id``'s row, made when it has none (a concurrent maker is no
    error), and locked."""
    db.execute(insert(UserAuthenticator).values(user_id=user_id).on_conflict_do_nothing())
    return _locked(db, user_id)


def begin(db: Session, user_id: int) -> str:
    """A new secret for ``user_id`` to set up, kept sealed as the pending one
    until a code confirms it; replaces any earlier pending one. Commits."""
    secret = pyotp.random_base32()
    row = _row_for_update(db, user_id)
    row.pending_secret_enc = admin_crypto.encrypt(secret_key(db), user_id, secret)
    db.commit()
    _log.info("authenticator set-up started for user id=%s", user_id)
    return secret


def _open_pending(db: Session, row: UserAuthenticator) -> str | None:
    key = secret_key(db)  # a missing key file is the server's problem, never "start again"
    try:
        return admin_crypto.decrypt(key, row.user_id, row.pending_secret_enc)
    except admin_crypto.AdminKeyError:
        _log.warning("authenticator set-up refused for user id=%s: the pending secret doesn't open", row.user_id)
        return None


def pending_secret(db: Session, user_id: int) -> str | None:
    """The secret being set up, or None when there is none or it doesn't open."""
    row = db.get(UserAuthenticator, user_id)
    return None if row is None or row.pending_secret_enc is None else _open_pending(db, row)


def finish(db: Session, user_id: int, code: str, *, now: float | None = None) -> list[str] | SetUpRefused:
    """Turn the pending secret on once ``code`` proves the authenticator app
    has it: bumps ``version`` and records the step, so the confirming code
    can't sign in again. Returns the ten new recovery codes. Commits."""
    row = _locked(db, user_id)
    usable = row is not None and row.pending_secret_enc is not None and row.secret_enc is None
    secret = _open_pending(db, row) if usable else None
    if secret is None:
        db.rollback()
        return SetUpRefused.RESTART
    step = matching_step(secret, code, now)
    if step is None:
        db.rollback()
        return SetUpRefused.WRONG
    row.secret_enc = row.pending_secret_enc
    row.pending_secret_enc = None
    row.version += 1
    row.last_step = step
    codes = recovery_codes.store_new_codes(db, user_id)
    db.commit()
    _log.warning("authenticator turned on for user id=%s", user_id)
    return codes


def _forget(db: Session, user_id: int) -> bool:
    """``clear`` without its commit."""
    row = _locked(db, user_id)
    if row is None or (row.secret_enc is None and row.pending_secret_enc is None):
        return False
    row.secret_enc = row.pending_secret_enc = row.last_step = None
    row.version += 1
    recovery_codes.delete_codes(db, user_id)
    return True


def clear(db: Session, user_id: int) -> bool:
    """Forget ``user_id``'s authenticator, any set-up in progress and its
    recovery codes; bumps ``version``. False when there was nothing to
    clear. Commits."""
    if not _forget(db, user_id):
        db.rollback()
        return False
    db.commit()
    _log.warning("authenticator cleared for user id=%s", user_id)
    return True


def reset_authenticator(db: Session, username: str) -> str:
    """Forget ``username``'s authenticator and paired phones (a lost phone), for
    ``admin-reset-totp``: any account, with a role or not. It signs in with the
    password alone again (an account with a role sets a new one up first), and
    its panel sessions end. The phones go even when there is no authenticator:
    the lost phone may be one that opens the panel by itself. Commits."""
    user = db.scalar(select(User).where(User.username_key == username_key(username)))
    if user is None:
        raise AdminAccountError(f"no account is called {username!r}")
    # held until the commit, so a phone being paired meanwhile goes too (admin_devices.pair); key_share,
    # as in credentials.lock_unchanged
    db.query(User.id).filter(User.id == user.id).with_for_update(key_share=True).first()
    cleared, phones = _forget(db, user.id), admin_devices.forget_all(db, user.id)
    if not cleared and not phones:
        raise AdminAccountError(f"{username} has no authenticator and no paired phone")
    db.commit()
    _log.warning("authenticator reset for %s: cleared=%s, paired phones removed=%d", username, cleared, phones)
    done = ["authenticator cleared; it is set up again at the next sign-in"] if cleared else []
    done += [f"paired phones removed: {phones}"] if phones else []
    return f"{username}: {'; '.join(done)}"
