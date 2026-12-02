#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/30 21:49:38.309685
Revised: 2026/12/02 18:48:58.081443

The sealing of admin accounts' authenticator secrets (users/admin_crypto.py):
a round trip, a secret bound to its account, tampering refused, and a key
file created once, never silently replaced.
"""

import os
import stat
import sys

import pytest

from renar_backend.users import admin_crypto
from renar_backend.users.admin_crypto import AdminKeyError

TOTP_SEED = "JBSWY3DPEHPK3PXP"


@pytest.fixture
def key(tmp_path) -> bytes:
    return admin_crypto.load_key(tmp_path / "admin.key", secrets_exist=False)


def test_round_trip(key):
    sealed = admin_crypto.encrypt(key, 7, TOTP_SEED)

    assert TOTP_SEED.encode() not in sealed
    assert admin_crypto.decrypt(key, 7, sealed) == TOTP_SEED


def test_each_seal_uses_a_fresh_nonce(key):
    assert admin_crypto.encrypt(key, 7, TOTP_SEED) != admin_crypto.encrypt(key, 7, TOTP_SEED)


def test_a_secret_copied_onto_another_account_is_refused(key):
    sealed = admin_crypto.encrypt(key, 7, TOTP_SEED)

    with pytest.raises(AdminKeyError, match="id=8"):
        admin_crypto.decrypt(key, 8, sealed)


def test_tampered_bytes_are_refused(key):
    sealed = bytearray(admin_crypto.encrypt(key, 7, TOTP_SEED))
    sealed[-1] ^= 1

    with pytest.raises(AdminKeyError):
        admin_crypto.decrypt(key, 7, bytes(sealed))


def test_another_key_is_refused(key, tmp_path):
    other = admin_crypto.load_key(tmp_path / "other.key", secrets_exist=False)

    with pytest.raises(AdminKeyError):
        admin_crypto.decrypt(other, 7, admin_crypto.encrypt(key, 7, TOTP_SEED))


def test_the_key_is_created_once_and_then_reused(tmp_path):
    path = tmp_path / "admin.key"

    first = admin_crypto.load_key(path, secrets_exist=False)
    again = admin_crypto.load_key(path, secrets_exist=True)

    assert len(first) == admin_crypto.KEY_BYTES
    assert again == first


@pytest.mark.skipif(sys.platform == "win32", reason="POSIX permission bits")
def test_the_key_file_is_readable_by_its_owner_only(tmp_path):
    path = tmp_path / "admin.key"
    admin_crypto.load_key(path, secrets_exist=False)

    assert stat.S_IMODE(os.stat(path).st_mode) == 0o600


def test_a_missing_key_with_secrets_present_is_an_error_naming_the_file(tmp_path):
    path = tmp_path / "admin.key"

    with pytest.raises(AdminKeyError, match="admin.key"):
        admin_crypto.load_key(path, secrets_exist=True)
    assert not path.exists()  # never silently replaced


def test_a_key_of_the_wrong_size_is_refused(tmp_path):
    path = tmp_path / "admin.key"
    path.write_bytes(b"short")

    with pytest.raises(AdminKeyError, match="5 bytes"):
        admin_crypto.load_key(path, secrets_exist=False)


def test_an_unreadable_key_is_an_error(tmp_path):
    with pytest.raises(AdminKeyError, match="can't be read"):
        admin_crypto.load_key(tmp_path, secrets_exist=False)  # a folder, not a file
