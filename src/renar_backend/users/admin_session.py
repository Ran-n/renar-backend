#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/09 23:21:23.494179
Revised: 2026/12/19 23:05:11.129595

The admin panel's session cookie: who signed in, held statelessly.

The cookie is a JWT signed with ``settings.secret_key`` whose audience
(``renar-admin``) keeps an app user's access token from ever passing as an
admin session, and the reverse. ``sub`` is ``acct:<user id>`` of a renar
account with a role, and ``cred`` a fingerprint of that account's role,
authenticator version and password hash and of the server's secret key,
recomputed on every request: a revoke, a role change, re-enrolment or a
password change ends the session at once, without a session table.

An account that hasn't set up its authenticator gets an ``enrol`` session:
it opens only the enrolment page until a correct code for the secret being
set up (kept in ``user_authenticators``, users/authenticator.py) makes it a
full session.

A paired phone's session also carries its device id (``dev``): removing the
phone ends it. Such a session isn't ``strong`` (no password + code): it may do
everything its account may, but hiding a new-phone notice takes a code too.

There is no sliding renewal: 8 hours after sign-in the next request goes
back to the login page. Credentials are checked in users/admin_login.py.
Scripts that can't type a code (the APK upload) use ``ADMIN_API_TOKEN``
instead, see ``api_token_ok``.
"""

import logging
import secrets
import time
from dataclasses import dataclass

import blake3
import jwt
from sqlalchemy import select
from sqlalchemy.orm import Session, object_session

from ..config import settings
from ..models import AdminAccount, AdminDevice, User, UserAuthenticator

_log = logging.getLogger(__name__)

COOKIE_NAME = "renar_admin"
AUDIENCE = "renar-admin"
SESSION_SECONDS = 8 * 60 * 60
_ALGORITHM = "HS256"
_ACCOUNT_PREFIX = "acct:"
STAGE_FULL = "full"
STAGE_ENROL = "enrol"
STAGE_CODE = "code"  # the password passed; only the code step opens
CODE_STEP_SECONDS = 10 * 60
# How the panel names a sign-in through ADMIN_API_TOKEN in its logs.
API_TOKEN_USER = "api-token"  # nosec B105  # a log label, not a secret


@dataclass(frozen=True)
class AdminUser:
    """Who a panel request comes from."""

    user_id: int
    username: str
    role: str
    stage: str = STAGE_FULL
    device_id: int | None = None  # the paired phone that signed in, if one did
    # signed in with password + code (not a phone): confirms a new phone without
    # typing a code again
    strong: bool = True


def panel_configured(db: Session) -> bool:
    """Whether anyone can sign in: some account has a role."""
    return db.scalar(select(AdminAccount.user_id).limit(1)) is not None


def same_secret(given: str, expected: str) -> bool:
    """Constant-time comparison of what a caller sent. Compared as bytes:
    compare_digest raises TypeError on non-ASCII str, which a caller can send."""
    return secrets.compare_digest(given.encode(), expected.encode())


def _fingerprint(*parts: str) -> str:
    return blake3.blake3("\0".join(parts).encode()).hexdigest()[:16]


def authenticator_version(db: Session, user_id: int) -> int:
    """The version of ``user_id``'s authenticator (users/authenticator.py), 0
    when it never had one. Read fresh each time: a set-up or reset earlier in
    the same session must already count."""
    return db.scalar(select(UserAuthenticator.version).where(UserAuthenticator.user_id == user_id)) or 0


def account_fingerprint(account: AdminAccount, user: User) -> str:
    version = authenticator_version(object_session(user), user.id)
    return _fingerprint(account.role, str(version), user.password_hash, settings.secret_key)


def _encode(claims: dict, now: float | None) -> str:
    iat = int(time.time() if now is None else now)
    lifetime = CODE_STEP_SECONDS if claims.get("stage") == STAGE_CODE else SESSION_SECONDS
    claims = {**claims, "aud": AUDIENCE, "iat": iat, "exp": iat + lifetime}
    return jwt.encode(claims, settings.secret_key, algorithm=_ALGORITHM)


@dataclass(frozen=True)
class SessionKind:
    """How a session started: ``stage`` (full, code or enrol) and the phone
    that signed in, if one did."""

    stage: str = STAGE_FULL
    device_id: int | None = None


def issue_account_session(
    account: AdminAccount, user: User, kind: SessionKind | None = None, *, now: float | None = None
) -> str:
    """A session for an account with a role."""
    kind = kind or SessionKind()
    claims = {"sub": f"{_ACCOUNT_PREFIX}{user.id}", "cred": account_fingerprint(account, user), "stage": kind.stage}
    if kind.device_id is not None:
        claims["dev"] = kind.device_id
    return _encode(claims, now)


def _claims(token: str | None) -> dict | None:
    if not token:
        return None
    try:
        return jwt.decode(token, settings.secret_key, algorithms=[_ALGORITHM], audience=AUDIENCE)
    except jwt.InvalidTokenError as exc:
        _log.debug("admin session rejected: %s", exc)  # an expired cookie is normal, not an error
        return None


def signed_session(token: str | None) -> bool:
    """Whether ``token`` is an unexpired, full session cookie this server
    signed, without checking it against the database (for middleware; routes
    check fully). A code or enrol session only passed the password, so it
    doesn't count."""
    claims = _claims(token)
    return claims is not None and claims.get("stage", STAGE_FULL) == STAGE_FULL


def _account_user(claims: dict, db: Session) -> AdminUser | None:
    raw_id = str(claims["sub"]).removeprefix(_ACCOUNT_PREFIX)
    if not raw_id.isdigit():
        return None
    row = db.execute(
        select(User, AdminAccount).join(AdminAccount, AdminAccount.user_id == User.id).where(User.id == int(raw_id))
    ).first()
    if row is None:
        return None  # revoked, or the account is gone
    user, account = row
    if user.banned or user.deletion_requested_at is not None:
        return None
    if not secrets.compare_digest(str(claims.get("cred", "")), account_fingerprint(account, user)):
        _log.debug("admin session rejected: role, authenticator or password changed for user id=%s", user.id)
        return None
    device_id = claims.get("dev")
    if device_id is not None and not _device_belongs(db, device_id, user.id):
        _log.debug("admin session rejected: phone id=%s was removed", device_id)
        return None
    return AdminUser(
        user_id=user.id,
        username=user.username,
        role=account.role,
        stage=str(claims.get("stage", STAGE_FULL)),
        device_id=device_id,
        strong=device_id is None,
    )


def _device_belongs(db: Session, device_id: object, user_id: int) -> bool:
    if not isinstance(device_id, int):
        return False
    stmt = select(AdminDevice.id).where(AdminDevice.id == device_id, AdminDevice.user_id == user_id)
    return db.scalar(stmt) is not None


def read_any_session(token: str | None, db: Session) -> AdminUser | None:
    """Who a valid cookie belongs to, full, waiting for its code or enrolling,
    else None."""
    claims = _claims(token)
    if claims is None or not str(claims.get("sub", "")).startswith(_ACCOUNT_PREFIX):
        return None
    return _account_user(claims, db)


def read_session(token: str | None, db: Session) -> AdminUser | None:
    """Who a valid, full session cookie belongs to, else None. A code or
    enrol session isn't one: each opens only its own sign-in step."""
    admin = read_any_session(token, db)
    return admin if admin is not None and admin.stage == STAGE_FULL else None


def api_token_ok(authorization: str | None) -> bool:
    """True for ``Authorization: Bearer <ADMIN_API_TOKEN>`` when a token is set."""
    if not settings.admin_api_token or not authorization:
        return False
    scheme, _, value = authorization.partition(" ")
    return scheme.lower() == "bearer" and same_secret(value.strip(), settings.admin_api_token)
