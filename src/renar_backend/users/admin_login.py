#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/30 22:12:15.764624
Revised: 2026/12/25 19:50:20.765842

Checking what someone types on the admin sign-in pages.

Only renar accounts with a role sign in. A password hash is always checked
(the account's, or a decoy one when the username has no role), so the
response time tells neither which accounts exist nor which have a role.

Signing in takes two steps. The password comes first (check_password): an
account with an authenticator then gets a short ``code`` session that opens
only the code step (check_code); one without signs in with the password alone
and has to set one up first (routers/admin/enrol.py). The authenticator
itself, shared with the app's sign-in, is users/authenticator.py.
"""

import logging
from dataclasses import dataclass

from sqlalchemy import select
from sqlalchemy.orm import Session

from ..models import AdminAccount, User
from . import authenticator
from .admin_session import STAGE_CODE, STAGE_ENROL, STAGE_FULL
from .auth import verify_password
from .credentials import decoy_hash
from .security import TYPED_NAME_MAX
from .username_key import username_key

_log = logging.getLogger(__name__)


@dataclass(frozen=True)
class SignIn:
    """A sign-in step that passed: a password that now needs the code
    (``code``), one whose account must set up its authenticator (``enrol``),
    or a code that opens the panel (``full``)."""

    user_id: int
    username: str
    stage: str
    recovery_left: int | None = None  # set when a recovery code was spent


def account_with_role(db: Session, username: str) -> tuple[User, AdminAccount] | None:
    if len(username) > TYPED_NAME_MAX:
        return None  # no username is that long
    row = db.execute(
        select(User, AdminAccount)
        .join(AdminAccount, AdminAccount.user_id == User.id)
        .where(User.username_key == username_key(username))
    ).first()
    return None if row is None else (row[0], row[1])


def _may_sign_in(user: User) -> bool:
    return not user.banned and user.deletion_requested_at is None


def check_password(db: Session, username: str, password: str) -> SignIn | None:
    """The first step: whom this username and password sign in, if anyone,
    and whether they need the code next or must set up an authenticator."""
    found = account_with_role(db, username)
    password_ok = verify_password(password, found[0].password_hash if found else decoy_hash())
    if found is None or not password_ok or not _may_sign_in(found[0]):
        return None
    user = found[0]
    stage = STAGE_CODE if authenticator.is_enabled(db, user.id) else STAGE_ENROL
    return SignIn(user_id=user.id, username=user.username, stage=stage)


def check_code(db: Session, user_id: int, code: str, *, now: float | None = None) -> SignIn | authenticator.CodeCheck:
    """The second step: an authenticator code (or one recovery code) for the
    account that passed check_password. Refused: CodeCheck.WRONG, or
    CodeCheck.REUSED for a right authenticator code whose time step was used."""
    user, account = db.get(User, user_id), db.get(AdminAccount, user_id)
    if user is None or account is None or not _may_sign_in(user):
        return authenticator.CodeCheck.WRONG
    checked, left = authenticator.check_sign_in_code(db, user_id, code, now=now)
    if checked is not authenticator.CodeCheck.ACCEPTED:
        return checked
    return SignIn(user_id=user.id, username=user.username, stage=STAGE_FULL, recovery_left=left)
