#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/06 21:49:33.988054
Revised: 2026/12/14 04:33:16.128156

Making an account: the one path behind POST /auth/register and the server's
``user-create`` command, so both keep the same username rules, email
normalisation, taken-and-cooldown check and password hashing.

The register route adds what only a stranger needs (the human check, the
invite, the closed-registration switch, the Terms box and the emailed code);
the command is run by the server's operator, who vouches for the address
instead.
"""

import logging

from pydantic import TypeAdapter, ValidationError
from sqlalchemy.exc import IntegrityError
from sqlalchemy.orm import Session

from ..database import constraint_failure, is_unique_violation
from ..models import User
from ..schemas.auth import AccountDetails, UsernameAvailability
from .auth import hash_password
from .credentials import normalize_email, username_on_cooldown
from .username_key import username_key

_log = logging.getLogger(__name__)
# The unique indexes behind the username and e-mail checks (models.User, unique=True).
IDENTITY_INDEXES = ("ix_users_username", "ix_users_username_key", "ix_users_email")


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


def name_taken(db: Session, username: str) -> bool:
    """True when an account holds this name or one that counts as the same (users/username_key.py)."""
    return db.query(User.id).filter(User.username_key == username_key(username)).first() is not None


def _name_held(db: Session, username: str) -> bool:
    """The one rule for "this name can't be registered now": signup and the live check both ask it."""
    return name_taken(db, username) or username_on_cooldown(username, db)


def identity_taken(username: str, email: str, db: Session) -> bool:
    """True when another account has the username or the email, or the username is on its cooldown."""
    email_taken = db.query(User.id).filter(User.email == normalize_email(email)).first() is not None
    return email_taken or _name_held(db, username)


# The register form's username field alone, with its limits.
_USERNAME_FIELD = TypeAdapter(AccountDetails.model_fields["username"].rebuild_annotation())


def _form_message(exc: ValidationError) -> str:
    """The form's own words for the first problem, without pydantic's "Value error, " prefix."""
    first = exc.errors()[0]
    error = first.get("ctx", {}).get("error")
    return str(error) if error is not None else first["msg"]


def username_availability(username: str, db: Session) -> UsernameAvailability:
    """Whether the signup would take this name right now, by the signup's own rules."""
    try:
        name = _USERNAME_FIELD.validate_python(username)
    except ValidationError as exc:
        _log.debug("username refused by the signup rules: %s", type(exc).__name__)
        return UsernameAvailability(available=False, reason="invalid", message=_form_message(exc))
    if _name_held(db, name):
        return UsernameAvailability(available=False, reason="taken")
    return UsernameAvailability(available=True)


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
        if not any(is_unique_violation(exc, name) for name in IDENTITY_INDEXES):
            _log.error(
                "operator create failed on a database constraint that is not a duplicate: %s", constraint_failure(exc)
            )
            raise
        raise AccountRefused("username or email already taken") from None
    db.refresh(user)
    _log.info("operator created user: id=%s", user.id)
    return user
