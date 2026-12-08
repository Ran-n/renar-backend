#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/06 21:49:33.988054
Revised: 2026/12/09 00:20:14.481005

Making an account: the one path behind POST /auth/register and the server's
``user-create`` command, so both keep the same username rules, email
normalisation, taken-and-cooldown check and password hashing.

The register route adds what only a stranger needs (the human check, the
invite, the closed-registration switch, the Terms box and the emailed code);
the command is run by the server's operator, who vouches for the address
instead.
"""

import logging

from pydantic import ValidationError
from sqlalchemy import or_
from sqlalchemy.exc import IntegrityError
from sqlalchemy.orm import Session

from ..database import is_unique_violation
from ..models import User
from ..schemas.auth import AccountDetails
from .auth import hash_password
from .credentials import normalize_email, username_on_cooldown

_log = logging.getLogger(__name__)
# The unique indexes behind the username and e-mail checks (models.User, unique=True).
_IDENTITY_INDEXES = ("ix_users_username", "ix_users_email")


class AccountRefused(Exception):
    """The details can't make an account; the message says why, in one line."""


def check_details(username: str, email: str, password: str) -> AccountDetails:
    """The details as the register form would accept them, or AccountRefused naming the first problem."""
    try:
        return AccountDetails(username=username, email=email, password=password)
    except ValidationError as exc:
        first = exc.errors()[0]
        field = ".".join(str(part) for part in first["loc"]) or "input"
        raise AccountRefused(f"{field}: {first['msg']}") from None


def identity_taken(username: str, email: str, db: Session) -> bool:
    """True when another account has the username or the email, or the username is on its cooldown."""
    email = normalize_email(email)
    taken = db.query(User.id).filter(or_(User.username == username, User.email == email)).first()
    return taken is not None or username_on_cooldown(username, db)


def new_user(username: str, email: str, password: str) -> User:
    """An unsaved User whose address still waits for its emailed code and who accepted no Terms yet."""
    return User(
        username=username,
        email=normalize_email(email),
        password_hash=hash_password(password),
        email_confirmed=False,
        email_confirmation_bypassed=False,
    )


def skip_email_confirmation(user: User) -> None:
    """Count the address as confirmed though nobody proved it: the panel shows it as bypassed."""
    user.email_confirmed = True
    user.email_confirmation_bypassed = True


def create_for_operator(db: Session, username: str, email: str, *, password: str) -> User:
    """The server operator's account creation (``user-create``): the form's checks, none of a stranger's gates.

    No human check, invite or closed-registration switch applies, and no code is emailed: the operator vouches
    for the address, so it counts as confirmed and shows as bypassed. No Terms acceptance is recorded, since
    nobody ticked the box. Raises AccountRefused with the reason.
    """
    details = check_details(username, email, password)
    if identity_taken(details.username, details.email, db):
        raise AccountRefused("username or email already taken (or the username was released too recently)")
    user = new_user(details.username, details.email, details.password)
    skip_email_confirmation(user)
    db.add(user)
    try:
        db.commit()
    except IntegrityError as exc:
        db.rollback()
        if not any(is_unique_violation(exc, name) for name in _IDENTITY_INDEXES):
            _log.error("operator create failed on a database constraint that is not a duplicate: %s", exc)
            raise
        raise AccountRefused("username or email already taken") from None
    db.refresh(user)
    _log.info("operator created user: id=%s", user.id)
    return user
