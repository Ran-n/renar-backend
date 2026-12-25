#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 02:51:23.429713
Revised: 2026/12/25 20:51:44.987961

An operator's edit of an account's username or e-mail address, from the
admin panel (routers/admin/users.py) or the ``user-edit`` command
(user_cli.py): one function, so the two can't drift.

Both cleaners mirror the normalization registration applies (credentials.normalize_email
for the address, users/username_key.py for the name),
or the edit could create a case-variant duplicate (Foo@Example.com next to
foo@example.com) that the unique index doesn't catch. A rename picked as a
moderation measure records a decision and e-mails the user the reasons
(moderation/decisions.py); "Not a moderation measure" (a typo fix) records
nothing.
"""

import logging
from dataclasses import dataclass

from sqlalchemy.exc import IntegrityError
from sqlalchemy.orm import Session

from ..constants import EMAIL_RE, USERNAME_NO_AT, USERNAME_TAKEN
from ..database import constraint_failure, is_unique_violation
from ..models import ModerationAction, User
from ..moderation.decisions import Measure, moderation_transaction
from ..moderation.reasons import Ruling, optional_reason
from ..refusal import ActionRefused
from . import credentials, email_confirmation
from .registration import IDENTITY_INDEXES, name_taken
from .username_key import username_key, username_problem

_log = logging.getLogger(__name__)

# The same bounds registration enforces (schemas.UserCreate.username).
USERNAME_MIN = 3
USERNAME_MAX = 50


@dataclass(frozen=True)
class AccountEdit:
    """The new username and address (None: unchanged), and the ruling that
    says whether a rename is a moderation measure."""

    username: str | None
    email: str | None
    ruling: Ruling


def clean_username(db: Session, user: User, value: str | None) -> str | None:
    """The username to store, None when it doesn't change."""
    name = user.username if value is None else value.strip()
    if name == user.username:
        return None
    if not USERNAME_MIN <= len(name) <= USERNAME_MAX or "\x00" in name:
        raise ActionRefused(422, f"Username must be {USERNAME_MIN}-{USERNAME_MAX} characters")
    if "@" in name:
        raise ActionRefused(422, USERNAME_NO_AT)
    if problem := username_problem(name):
        raise ActionRefused(422, problem)
    # Another spelling of the account's own name (a case fix) is always free. A
    # released name cools down here too, as for self-rename and signup.
    if username_key(name) != user.username_key and (name_taken(db, name) or credentials.username_on_cooldown(name, db)):
        raise ActionRefused(409, USERNAME_TAKEN)
    return name


def clean_email(db: Session, user: User, value: str | None) -> str | None:
    """The address to store, None when it doesn't change."""
    email = user.email if value is None else credentials.normalize_email(value)
    if email == user.email:
        return None
    if not EMAIL_RE.match(email):
        raise ActionRefused(422, "Invalid email address")
    if db.query(User).filter(User.email == email).first():
        raise ActionRefused(409, "Email already taken")
    return email


def username_measure(user: User, new_username: str, ruling: Ruling) -> Measure | None:
    """A username changed as a moderation measure gets a decision and a
    statement; "Not a moderation measure" (a typo fix) gets neither."""
    action = ModerationAction.username_reset
    picked = optional_reason(action, ruling.reason)
    if picked is None:
        return None
    return Measure(
        action=action,
        reason=picked,
        moderator=ruling.moderator,
        user=user,
        details=ruling.details,
        content=user.username,
        new_username=new_username,
        old_username=user.username,
    )


def apply_edit(db: Session, user: User, new_username: str | None, *, new_email: str | None) -> None:
    """Write the edit without committing; refused (409) when another account
    took the name or the address since the check. A new address voids the codes
    mailed before it: they prove the old one."""
    user.username = new_username or user.username
    user.email = new_email or user.email
    try:
        db.flush()
    except IntegrityError as exc:
        db.rollback()
        if not any(is_unique_violation(exc, name) for name in IDENTITY_INDEXES):
            _log.error(
                "the account edit failed on a database constraint that is not a duplicate: %s", constraint_failure(exc)
            )
            raise
        raise ActionRefused(409, "Username or email already taken") from exc
    # After the flush: the account's row is locked, so no code is claimed meanwhile.
    if new_email:
        email_confirmation.cancel_email_change(db, user)
        email_confirmation.consume_codes(db, user, "register")


def edit(db: Session, user: User, change: AccountEdit, *, background_tasks) -> None:
    """Check and store the edit, with its decision when the rename is a
    measure; ``background_tasks`` sends the decision's e-mails."""
    new_username = clean_username(db, user, change.username)
    new_email = clean_email(db, user, change.email)
    measure = username_measure(user, new_username, change.ruling) if new_username else None
    apply_edit(db, user, new_username, new_email=new_email)
    # Commits the rename and its decision together: neither exists alone.
    with moderation_transaction(db, background_tasks) as ledger:
        if measure is not None:
            ledger.record(measure)
