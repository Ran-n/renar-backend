#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/30 21:46:24.456870
Revised: 2026/12/01 10:28:42.360060

Encryption of admin accounts' authenticator secrets.

AES-256-GCM with a 32-byte key kept in a file outside the database
(``ADMIN_KEY_FILE``), so a database dump alone can't make codes. The user id
is the associated data: a ciphertext copied onto another account's row
doesn't decrypt. The key is created on first use with mode 0600, but only
while no encrypted secret exists: a missing key then means the file was lost
or moved, and making a new one would silently lock every admin out.
"""

import logging
import os
import secrets
from pathlib import Path

from cryptography.exceptions import InvalidTag
from cryptography.hazmat.primitives.ciphers.aead import AESGCM

_log = logging.getLogger(__name__)

KEY_BYTES = 32
NONCE_BYTES = 12


class AdminKeyError(RuntimeError):
    """The key file is missing, unreadable or malformed, or a secret doesn't decrypt."""


def _aad(user_id: int) -> bytes:
    return f"renar-admin-totp:{user_id}".encode()


def load_key(path: Path, *, secrets_exist: bool) -> bytes:
    """The key in ``path``, created when absent and no secret depends on it yet."""
    try:
        key = path.read_bytes()
    except FileNotFoundError:
        if secrets_exist:
            raise AdminKeyError(
                f"admin key file {path} is missing but encrypted authenticator secrets exist; "
                "restore it from its backup (a new key can't read them)"
            ) from None
        return _create_key(path)
    except OSError as exc:
        raise AdminKeyError(f"admin key file {path} can't be read: {exc}") from exc
    if len(key) != KEY_BYTES:
        raise AdminKeyError(f"admin key file {path} holds {len(key)} bytes, not {KEY_BYTES}")
    return key


def _create_key(path: Path) -> bytes:
    key = secrets.token_bytes(KEY_BYTES)
    path.parent.mkdir(parents=True, exist_ok=True)
    # O_EXCL: two processes creating it at once can't both win and diverge
    fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL | getattr(os, "O_BINARY", 0), 0o600)
    with os.fdopen(fd, "wb") as handle:
        handle.write(key)
    _log.warning("created admin key file %s; back it up apart from the database", path)
    return key


def encrypt(key: bytes, user_id: int, secret: str) -> bytes:
    """``secret`` sealed for ``user_id``: nonce first, then ciphertext and tag."""
    nonce = secrets.token_bytes(NONCE_BYTES)
    return nonce + AESGCM(key).encrypt(nonce, secret.encode(), _aad(user_id))


def decrypt(key: bytes, user_id: int, sealed: bytes) -> str:
    """The secret sealed for ``user_id``; raises AdminKeyError when it was
    sealed for another account, with another key, or altered."""
    nonce, body = sealed[:NONCE_BYTES], sealed[NONCE_BYTES:]
    try:
        return AESGCM(key).decrypt(nonce, body, _aad(user_id)).decode()
    except (InvalidTag, ValueError) as exc:
        raise AdminKeyError(f"the authenticator secret of user id={user_id} doesn't decrypt") from exc
