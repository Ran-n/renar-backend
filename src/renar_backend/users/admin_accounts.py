#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/30 21:46:44.195690
Revised: 2026/12/13 21:52:05.510766

Admin roles on renar accounts: grant, revoke, list, and the rule that the
panel always keeps at least one ``admin``.

Every change that could remove the last admin (a revoke, a demotion to
moderator, deleting or starting to delete the account) first locks every
``admin`` row (``SELECT … FOR UPDATE``), so two at once can't both pass the
count: the second waits for the first, then sees what it left.
"""

import logging
from dataclasses import dataclass
from datetime import datetime
from pathlib import Path

from sqlalchemy import select
from sqlalchemy.orm import Session

from ..config import settings
from ..models import AdminAccount, AdminRole, User, UserAuthenticator
from . import admin_crypto
from .username_key import username_key

_log = logging.getLogger(__name__)


class AdminAccountError(Exception):
    """A role change refused; the message is the one-line reason."""


LAST_ADMIN_MESSAGE = "it is the last admin account; grant another admin first"


@dataclass(frozen=True)
class AdminListing:
    username: str
    role: str
    granted_at: datetime


def _user_by_name(db: Session, username: str) -> User:
    user = db.scalar(select(User).where(User.username_key == username_key(username)))
    if user is None:
        raise AdminAccountError(f"no account is called {username!r}")
    return user


def _lock_admins(db: Session) -> list[int]:
    """The user ids holding the ``admin`` role, with their rows locked.

    Always locked first and in user-id order, before any single row: two
    changes that each locked their own row first would wait on each other."""
    stmt = (
        select(AdminAccount.user_id)
        .where(AdminAccount.role == AdminRole.admin)
        .order_by(AdminAccount.user_id)
        .with_for_update()
    )
    return list(db.scalars(stmt))


def is_last_admin(db: Session, user_id: int) -> bool:
    """True when ``user_id`` is the only ``admin``; locks the admin rows
    until the caller's transaction ends."""
    return _lock_admins(db) == [user_id]


def refuse_if_last_admin(db: Session, user: User) -> None:
    """Raise AdminAccountError when removing ``user`` would leave no admin."""
    if is_last_admin(db, user.id):
        raise AdminAccountError(f"{user.username}: {LAST_ADMIN_MESSAGE}")


def refuse_if_last_unbanned_admin(db: Session, user: User) -> None:
    """Raise AdminAccountError when banning ``user`` would leave no admin who
    can sign in (a banned admin can't, so it doesn't count)."""
    admins = _lock_admins(db)
    if user.id not in admins:
        return
    others = [user_id for user_id in admins if user_id != user.id]
    if not db.scalar(select(User.id).where(User.id.in_(others), User.banned.is_(False)).limit(1)):
        raise AdminAccountError(f"{user.username}: {LAST_ADMIN_MESSAGE}")


def grant(db: Session, username: str, role: AdminRole) -> str:
    """Give ``username`` ``role``; returns what happened, in one line. Commits."""
    user = _user_by_name(db, username)
    if user.banned:
        raise AdminAccountError(f"{username} is banned")
    if user.deletion_requested_at is not None:
        raise AdminAccountError(f"{username} is pending deletion")
    admins = _lock_admins(db)
    account = db.get(AdminAccount, user.id, with_for_update=True)
    if account is not None and account.role == role:
        db.rollback()
        return f"{username} already has the {role} role"
    if account is None:
        db.add(AdminAccount(user_id=user.id, role=role))
        change = f"granted {role}"
    else:
        if admins == [user.id]:
            raise AdminAccountError(f"{username}: {LAST_ADMIN_MESSAGE}")
        change = f"changed {account.role} to {role}"
        account.role = role
    db.commit()
    _log.warning("admin role %s for %s", change, username)
    return f"{username}: {change}"


def revoke(db: Session, username: str) -> str:
    """Take ``username``'s role away; returns what happened. Commits."""
    user = _user_by_name(db, username)
    admins = _lock_admins(db)
    account = db.get(AdminAccount, user.id, with_for_update=True)
    if account is None:
        raise AdminAccountError(f"{username} has no admin role")
    if admins == [user.id]:
        raise AdminAccountError(f"{username}: {LAST_ADMIN_MESSAGE}")
    role = account.role
    db.delete(account)
    db.commit()
    _log.warning("admin role %s revoked from %s", role, username)
    return f"{username}: revoked {role}"


def has_role(db: Session, user_id: int) -> bool:
    """Whether ``user_id`` has a panel role (and so must have an authenticator)."""
    return db.get(AdminAccount, user_id) is not None


def listing(db: Session) -> list[AdminListing]:
    """Everyone with a role, admins first, then by username."""
    rows = db.execute(
        select(User.username, AdminAccount.role, AdminAccount.granted_at)
        .join(AdminAccount, AdminAccount.user_id == User.id)
        .order_by(AdminAccount.role, User.username)
    )
    return [AdminListing(username=name, role=role, granted_at=at) for name, role, at in rows]


def secret_key(db: Session) -> bytes:
    """The key sealing authenticator secrets (``ADMIN_KEY_FILE``), created on
    first use while no secret depends on it yet (one in use or one being set
    up, users/authenticator.py)."""
    sealed = (UserAuthenticator.secret_enc.is_not(None)) | (UserAuthenticator.pending_secret_enc.is_not(None))
    stmt = select(UserAuthenticator.user_id).where(sealed).limit(1)
    exists = db.scalar(stmt) is not None
    return admin_crypto.load_key(Path(settings.admin_key_file), secrets_exist=exists)


LEFTOVER_LOGIN_KEYS = ("ADMIN_USERNAME", "ADMIN_PASSWORD_HASH", "ADMIN_PASSWORD", "ADMIN_TOTP_SECRET")


def leftover_login_problem(db: Session) -> str | None:
    """Why the server must not start while the retired shared admin login is
    still in .env, or None. With no admin account yet, deleting the lines
    first would lock the owner out, so the message says to grant one first."""
    found = [key for key in LEFTOVER_LOGIN_KEYS if getattr(settings, key.lower())]
    if not found:
        return None
    named = ", ".join(found)
    if db.scalar(select(AdminAccount.user_id).where(AdminAccount.role == AdminRole.admin).limit(1)) is None:
        return (
            f"{named} in .env: the shared admin login is gone. First give your own account the admin role "
            "(uv run admin-grant <username> admin), then delete these lines and start the server again"
        )
    return f"{named} in .env: the shared admin login is gone and is no longer read; delete these lines"
