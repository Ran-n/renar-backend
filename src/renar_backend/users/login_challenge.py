#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 03:54:12.044434
Revised: 2026/12/14 18:46:26.689370

The app's sign-in challenge: what /auth/login answers instead of a token when
the password alone isn't enough (users/sign_in.py).

A JWT signed with ``settings.secret_key`` under its own audience
(``renar-login-challenge``): no other reader of this server's tokens accepts
it (the app's access token and the panel's session cookie are checked without
that audience, or under another one), and an access token or a panel session
is never accepted as a challenge. It lives ten minutes and names one account
and one stage: ``code`` opens only POST /auth/login/code, ``enrol`` only the
authenticator set-up (an account with a role and no authenticator yet). A
``code`` challenge is spent by the sign-in it opens (``consume``), so it can't
sign in twice; an ``enrol`` one ends with the set-up (``fp`` changes).

``fp`` is a fingerprint of the account's password hash and authenticator
version, recomputed on every use: a password change, a finished set-up or a
reset ends every challenge issued before it. Every refusal reads the same
"sign in again", whatever went wrong.
"""

import logging
import threading
import time
import uuid

import blake3
import jwt
from fastapi import HTTPException, status
from sqlalchemy.orm import Session

from ..config import settings
from ..models import User
from .admin_session import authenticator_version, same_secret

_log = logging.getLogger(__name__)

AUDIENCE = "renar-login-challenge"
STAGE_CODE = "code"
STAGE_ENROL = "enrol"
LIFETIME_SECONDS = 10 * 60
EXPIRED = "This sign-in has expired; sign in again"
_ALGORITHM = "HS256"
# Challenges that already signed someone in: jti -> when the challenge expires.
# Kept until then (nothing else outlives it), so a spent one can't be reused.
_spent: dict[str, float] = {}
_spent_lock = threading.Lock()


def _fingerprint(db: Session, user: User) -> str:
    parts = (user.password_hash, str(authenticator_version(db, user.id)), settings.secret_key)
    return blake3.blake3("\0".join(parts).encode()).hexdigest()[:16]


def issue(db: Session, user: User, stage: str, *, now: float | None = None) -> str:
    """A challenge for ``user`` that opens ``stage`` only."""
    iat = int(time.time() if now is None else now)
    claims = {
        "sub": str(user.id),
        "stage": stage,
        "fp": _fingerprint(db, user),
        "aud": AUDIENCE,
        "iat": iat,
        "exp": iat + LIFETIME_SECONDS,
        "jti": uuid.uuid4().hex,
    }
    return jwt.encode(claims, settings.secret_key, algorithm=_ALGORITHM)


def is_challenge(token: str) -> bool:
    """Whether ``token`` claims to be a challenge (unverified: read() checks it)."""
    try:
        claims = jwt.decode(token, options={"verify_signature": False})
    except jwt.InvalidTokenError as exc:
        _log.debug("token is not a sign-in challenge: %s", type(exc).__name__)
        return False
    return claims.get("aud") == AUDIENCE


def _expired() -> HTTPException:
    return HTTPException(status_code=status.HTTP_401_UNAUTHORIZED, detail=EXPIRED)


def _decode(token: str) -> dict:
    try:
        return jwt.decode(
            token,
            settings.secret_key,
            algorithms=[_ALGORITHM],
            audience=AUDIENCE,
            options={"require": ["exp", "sub", "aud", "jti"]},
        )
    except jwt.InvalidTokenError as exc:
        _log.info("sign-in challenge refused: %s", exc)
        raise _expired() from None


def _prune(now: float) -> None:
    """Forget the spent challenges that have expired. Call under ``_spent_lock``."""
    for jti in [jti for jti, until in _spent.items() if until <= now]:
        del _spent[jti]


def _already_spent(jti: str) -> bool:
    with _spent_lock:
        _prune(time.time())
        return jti in _spent


def read(db: Session, token: str, stage: str) -> User:
    """The account a valid ``stage`` challenge names; 401 ``EXPIRED`` otherwise.
    A spent challenge is refused before any code is looked at, so a code sent
    with it is never used up. Reading doesn't spend it: a wrong code can be
    typed again (consume)."""
    claims = _decode(token)
    if _already_spent(claims["jti"]):
        _log.info("sign-in challenge refused: already used")
        raise _expired()
    raw_id = str(claims["sub"])
    user = db.get(User, int(raw_id)) if raw_id.isdigit() else None
    if claims.get("stage") != stage or user is None:
        _log.info("sign-in challenge refused: wrong stage or no such account")
        raise _expired()
    if not same_secret(str(claims.get("fp", "")), _fingerprint(db, user)):
        _log.info("sign-in challenge refused for user id=%s: password or authenticator changed", user.id)
        raise _expired()
    return user


def consume(token: str) -> None:
    """Spend a challenge whose sign-in succeeded: it answers ``EXPIRED`` from
    now on, though it still verifies. Atomic, so two concurrent successes with
    one challenge can't both sign in."""
    claims = _decode(token)
    now = time.time()
    with _spent_lock:
        _prune(now)
        if claims["jti"] in _spent:
            _log.info("sign-in challenge refused: already used")
            raise _expired()
        _spent[claims["jti"]] = float(claims["exp"])
