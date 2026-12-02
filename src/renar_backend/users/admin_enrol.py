#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/30 22:12:15.815920
Revised: 2026/12/01 10:28:42.511161

Setting up and resetting an admin account's authenticator.

An account with a role but no authenticator signs in with username and
password only and gets an enrol session (users/admin_session.py). The enrol
page shows a new secret once and carries it in that session, sealed for the
account (users/admin_crypto.py), until a correct code proves the
authenticator has it; only then is it stored. ``admin-reset-totp`` clears it
(a lost phone), so the account enrols again at the next sign-in.
"""

import base64
import binascii
import logging

import pyotp
from sqlalchemy.orm import Session

from ..models import AdminAccount
from . import admin_crypto, admin_recovery
from .admin_accounts import AdminAccountError, secret_key
from .admin_login import account_with_role, matching_step

_log = logging.getLogger(__name__)


def begin_enrolment(db: Session, user_id: int) -> tuple[str, str]:
    """A new authenticator secret for ``user_id``: the secret itself (to show
    once) and the same secret sealed for that account (to carry in the enrol
    session until a code confirms it)."""
    secret = pyotp.random_base32()
    sealed = admin_crypto.encrypt(secret_key(db), user_id, secret)
    return secret, base64.urlsafe_b64encode(sealed).decode()


def pending_secret(db: Session, user_id: int, pending: str) -> str | None:
    """The secret an enrol session carries, or None when it doesn't open."""
    try:
        sealed = base64.urlsafe_b64decode(pending.encode())
        return admin_crypto.decrypt(secret_key(db), user_id, sealed)
    except (binascii.Error, ValueError, admin_crypto.AdminKeyError):
        _log.warning("enrolment refused for user id=%s: the pending secret doesn't open", user_id)
        return None


def finish_enrolment(db: Session, user_id: int, pending: str, code: str, now: float | None = None) -> bool:
    """Store the pending secret once ``code`` proves the authenticator has it.
    Bumps ``totp_version`` (ending the enrol session) and records the step,
    so the confirming code can't sign in again. Commits."""
    secret = pending_secret(db, user_id, pending)
    step = None if secret is None else matching_step(secret, code, now)
    account = db.get(AdminAccount, user_id, with_for_update=True, populate_existing=True)
    if secret is None or step is None or account is None or account.totp_secret_enc is not None:
        db.rollback()
        return False
    account.totp_secret_enc = admin_crypto.encrypt(secret_key(db), user_id, secret)
    account.totp_version += 1
    account.totp_last_step = step
    db.commit()
    _log.warning("admin authenticator set up for user id=%s", user_id)
    return True


def reset_authenticator(db: Session, username: str) -> str:
    """Forget ``username``'s authenticator (lost phone): it enrols again at
    the next sign-in, and its sessions end. Commits."""
    found = account_with_role(db, username)
    if found is None:
        raise AdminAccountError(f"{username} has no admin role")
    _user, account = found
    account.totp_secret_enc = None
    account.totp_last_step = None
    account.totp_version += 1
    admin_recovery.delete_codes(db, account.user_id)
    db.commit()
    _log.warning("admin authenticator reset for %s", username)
    return f"{username}: authenticator cleared; it is set up again at the next sign-in"
