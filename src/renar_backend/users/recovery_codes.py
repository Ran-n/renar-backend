#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 03:52:25.546982
Revised: 2026/12/10 03:52:25.546982

One-time recovery codes of an account's authenticator (users/authenticator.py):
a lost phone still lets its owner in, once per code, without anyone running a
command over SSH.

Ten codes per account, ``xxxx-xxxx-xxxx`` from a 32-letter alphabet (60
random bits each), shown once and stored as BLAKE3 hashes. A plain fast hash
is enough because the codes are random, not chosen by people: 2**60 guesses
per code, with every wrong one counted against the account's code budget. A
code is used by ``UPDATE … WHERE used_at IS NULL``, so two requests can't
share one.
"""

import logging
import secrets

import blake3
from sqlalchemy import delete, func, select, update
from sqlalchemy.orm import Session

from ..models import AuthenticatorRecoveryCode, utcnow

_log = logging.getLogger(__name__)

CODES_PER_ACCOUNT = 10
# 32 symbols (no "l", "o", "0" or "1", which read alike), so each of the 12
# characters carries exactly 5 bits: 60 in all.
_ALPHABET = "abcdefghijkmnpqrstuvwxyz23456789"
_GROUPS = 3
_GROUP_LEN = 4


def _new_code() -> str:
    chars = "".join(secrets.choice(_ALPHABET) for _ in range(_GROUPS * _GROUP_LEN))
    return "-".join(chars[i : i + _GROUP_LEN] for i in range(0, len(chars), _GROUP_LEN))


def _normalize(code: str) -> str:
    """What was typed, without spaces or dashes, in lower case."""
    return code.replace("-", "").replace(" ", "").lower()


def looks_like_recovery_code(code: str) -> bool:
    """A recovery code rather than a 6-digit authenticator code."""
    cleaned = _normalize(code)
    return len(cleaned) == _GROUPS * _GROUP_LEN and cleaned.isascii() and cleaned.isalnum()


def _hash(code: str) -> str:
    return blake3.blake3(_normalize(code).encode()).hexdigest()


def store_new_codes(db: Session, user_id: int) -> list[str]:
    """Ten new codes for ``user_id``, every older one deleted (no commit)."""
    codes = [_new_code() for _ in range(CODES_PER_ACCOUNT)]
    delete_codes(db, user_id)
    db.add_all(AuthenticatorRecoveryCode(user_id=user_id, code_hash=_hash(code)) for code in codes)
    return codes


def replace_codes(db: Session, user_id: int) -> list[str]:
    """store_new_codes, committed; the codes themselves are returned once and
    never stored."""
    codes = store_new_codes(db, user_id)
    db.commit()
    _log.warning("new recovery codes for user id=%s", user_id)
    return codes


def delete_codes(db: Session, user_id: int) -> None:
    """Forget every recovery code of ``user_id`` (no commit)."""
    db.execute(delete(AuthenticatorRecoveryCode).where(AuthenticatorRecoveryCode.user_id == user_id))


def codes_left(db: Session, user_id: int) -> int:
    stmt = select(func.count()).where(
        AuthenticatorRecoveryCode.user_id == user_id, AuthenticatorRecoveryCode.used_at.is_(None)
    )
    return db.scalar(stmt) or 0


def use_code(db: Session, user_id: int, code: str) -> int | None:
    """Spend ``code`` for ``user_id``: the codes left afterwards, or None when
    it isn't one of theirs or was already used. Commits."""
    stmt = (
        update(AuthenticatorRecoveryCode)
        .where(
            AuthenticatorRecoveryCode.user_id == user_id,
            AuthenticatorRecoveryCode.code_hash == _hash(code),
            AuthenticatorRecoveryCode.used_at.is_(None),
        )
        .values(used_at=utcnow())
    )
    if db.execute(stmt).rowcount != 1:
        db.rollback()
        return None
    db.commit()
    left = codes_left(db, user_id)
    _log.warning("user id=%s signed in with a recovery code; %d left", user_id, left)
    return left
