#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/25 10:12:06.484646
Revised: 2026/12/25 21:01:46.889990

Who a username-or-email belongs to, and whether the password fits: the one
credential check behind /auth/login, the credential-based confirmation
endpoints and the web account-deletion form, so they share one brute-force
budget per account, and behind /auth/change_password, which has its own. That
budget refuses per address; across addresses it only slows a wrong password,
so an owner can't be locked out (see authenticate).
"""

import logging
from datetime import timedelta
from functools import lru_cache

from fastapi import HTTPException, status
from sqlalchemy.orm import Session

from ..models import ReleasedUsername, User, utcnow
from ..site_settings import get_site_settings
from .auth import hash_password, verify_password
from .security import (
    TYPED_NAME_MAX,
    Subject,
    admin_password_subject,
    authenticator_code_subject,
    check_guess_allowed,
    check_password_attempt_allowed,
    note_login_failure,
    note_login_success,
    reserve_password_attempt,
    reset_login_backoff,
)
from .username_key import username_key

_log = logging.getLogger(__name__)

MISTYPED_CURRENT_DETAIL = "Current password is incorrect"
WRONG_CREDENTIALS_DETAIL = "Incorrect username or password"


def normalize_email(email: str) -> str:
    """The stored form of an address: every whitespace character at either end
    removed (str.strip), then lower-cased. The database's check,
    ck_users_email_normalized, trims spaces only, so this is a superset of it:
    every value written through here passes the check, and a pasted address with
    a tab or a line break still signs in instead of failing the constraint.
    Keep it a superset; narrowing it to spaces would reverse that."""
    return email.strip().lower()


def find_account(identifier: str, db: Session) -> User | None:
    """The account an e-mail address or username belongs to. The address wins:
    an older account may carry someone else's address as its username (new
    ones can't contain "@"), and must not catch that person's sign-ins."""
    if "\x00" in identifier or len(identifier) > TYPED_NAME_MAX:
        return None  # no stored value holds a NUL (Postgres refuses to compare with one) or is that long
    by_email = db.query(User).filter(User.email == normalize_email(identifier)).first()
    if by_email is not None:
        return by_email
    return db.query(User).filter(User.username_key == username_key(identifier)).first()


@lru_cache(maxsize=1)
def decoy_hash() -> str:
    """A bcrypt hash no password opens, checked when there is no account so the
    response time doesn't tell which accounts exist."""
    return hash_password("no account has this password")


def _password_fits(user: User | None, password: str) -> bool:
    """Checks a hash for an unknown account too, so the response time doesn't
    tell which accounts exist."""
    if user is None:
        verify_password(password, decoy_hash())
        return False
    return verify_password(password, user.password_hash)


def _login_subject(user: User) -> Subject:
    return ("login", user.id)


def _password_change_subject(user: User) -> Subject:
    return ("change_password", user.id)


def authenticate(identifier: str, password: str, ip: str, *, db: Session) -> User:
    """The account these credentials open. 429 while what was typed is out of
    budget from this address, 401 when the credentials don't fit, 403 when the
    account is banned.

    Two budgets, see users/security.py: from one address, an out-of-budget
    name or account is refused, with the password untested, and answered like
    a wrong password. Across addresses the account-wide budget only slows a
    wrong password (note_login_failure): a right password always signs in, so
    a griefer can't lock an owner out from elsewhere. The account's own id is
    counted too, so its username and its address share one budget. A slowed
    wrong password waits without holding a database connection, and past the
    cap on waits it is answered at once (see note_login_failure)."""
    check_password_attempt_allowed(identifier, ip)
    user = find_account(identifier, db)
    # One account-wide budget whatever was typed: the account's id, not the
    # string (a name that matches no account keeps its own).
    subject: Subject = identifier
    if user is not None:
        subject = _login_subject(user)
        if not reserve_password_attempt(subject, ip):
            _log.warning("sign-in to user id=%s from %s refused: too many failures", user.id, ip)
            user = None
    if not _password_fits(user, password):
        note_login_failure(subject, db)
        raise HTTPException(status_code=status.HTTP_401_UNAUTHORIZED, detail=WRONG_CREDENTIALS_DETAIL)
    note_login_success(identifier, ip)
    note_login_success(_login_subject(user), ip)
    if user.banned:
        raise HTTPException(status_code=status.HTTP_403_FORBIDDEN, detail="This account has been banned")
    return user


def lock_unchanged(user: User, db: Session, refused_detail: str = WRONG_CREDENTIALS_DETAIL) -> None:
    """Read ``user`` again and hold its row until the transaction ends: what the
    caller checks and writes from here on can't cross another request's change to
    the account. 401 ``refused_detail`` when the account is gone or its password is
    no longer the one this request was let in with. Call it before changing
    anything on ``user``: a change not written yet would be lost. ``key_share``
    lets it past the rows an import of theirs is still writing: each refers to the
    account, and the import may wait for TMDB before it commits them."""
    let_in_with = user.password_hash
    current = db.query(User).filter(User.id == user.id).populate_existing().with_for_update(key_share=True).first()
    if current is None or current.password_hash != let_in_with:
        _log.warning("user id=%s: the password changed during the request; refused", user.id)
        raise HTTPException(status_code=status.HTTP_401_UNAUTHORIZED, detail=refused_detail)


def require_current_password(
    user: User, password: str, ip: str, *, refused_status: int = status.HTTP_401_UNAUTHORIZED
) -> None:
    """A signed-in user proving the password again. A stolen token must not
    give unlimited guesses at it; the budget is not the sign-in one, which
    anybody can run out to keep the owner from changing the password.
    ``refused_status`` answers a wrong password: 400 on a route where the app
    reads a 401 as an ended session."""
    subject = _password_change_subject(user)
    check_guess_allowed(subject, ip)
    if not verify_password(password, user.password_hash):
        raise HTTPException(status_code=refused_status, detail=MISTYPED_CURRENT_DETAIL)
    note_login_success(subject, ip)


def reset_backoff(user: User) -> None:
    """Forget every failure that keeps this account from being signed in to
    (admin action): what its owner types, and the account's own budgets."""
    subjects = (user.username, user.email, _login_subject(user), _password_change_subject(user))
    for subject in (*subjects, authenticator_code_subject(user.id), admin_password_subject(user.username)):
        reset_login_backoff(subject)


def username_on_cooldown(username: str, db: Session) -> bool:
    """Whether a deleted account's username is still held back (see
    ReleasedUsername), for registration and renaming alike."""
    cutoff = utcnow() - timedelta(days=get_site_settings(db).username_cooldown_days)
    return (
        db.query(ReleasedUsername)
        .filter(ReleasedUsername.username_key == username_key(username), ReleasedUsername.released_at >= cutoff)
        .first()
        is not None
    )
