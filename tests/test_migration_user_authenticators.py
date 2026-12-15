#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 04:06:12.046438
Revised: 2026/12/10 04:06:12.046438

Migration a7c3e5f19d20: the authenticator moves from ``admin_accounts`` to
``user_authenticators`` and the recovery codes follow it. An existing admin's
sealed secret, version and last used step are kept, so the same code works
before and after; the downgrade puts an admin's back and drops every other
account's. Runs the real alembic history in child processes against a
throwaway schema.
"""

import pyotp
import pytest

from renar_backend.users import admin_crypto
from renar_backend.users.authenticator import matching_step

pytestmark = pytest.mark.regression

_BEFORE = "4babb592e704"
_AFTER = "a7c3e5f19d20"
_KEY = bytes(range(32))
_SEED = "JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP"


def _user(scratch, name: str) -> int:
    return scratch.insert("users", username=name, username_key=name, email=f"{name}@example.com", password_hash="x")


def _opens(sealed: bytes, user_id: int) -> bool:
    """Whether ``sealed`` is still ``_SEED`` for ``user_id``: today's code matches."""
    return matching_step(admin_crypto.decrypt(_KEY, user_id, sealed), pyotp.TOTP(_SEED).now()) is not None


def test_an_admins_authenticator_moves_and_moves_back(scratch):
    scratch.migrate("upgrade", _BEFORE)
    ada = _user(scratch, "ada")
    sealed = admin_crypto.encrypt(_KEY, ada, _SEED)
    scratch.execute(
        "INSERT INTO admin_accounts (user_id, role, totp_secret_enc, totp_version, totp_last_step, granted_at) "
        f"VALUES ({ada}, 'admin', decode('{sealed.hex()}', 'hex'), 3, 42, now())",
        f"INSERT INTO admin_recovery_codes (user_id, code_hash) VALUES ({ada}, 'h1')",
    )
    assert _opens(scratch.rows("SELECT totp_secret_enc FROM admin_accounts")[0][0], ada)

    scratch.migrate("upgrade", _AFTER)

    row = scratch.rows("SELECT user_id, secret_enc, pending_secret_enc, version, last_step FROM user_authenticators")
    assert row == [(ada, sealed, None, 3, 42)]
    assert _opens(row[0][1], ada)
    assert scratch.rows("SELECT user_id, code_hash FROM authenticator_recovery_codes") == [(ada, "h1")]
    assert not {"totp_secret_enc", "totp_version", "totp_last_step"} & set(scratch.columns("admin_accounts"))
    assert not scratch.has_table("admin_recovery_codes")

    bob = _user(scratch, "bob")
    scratch.execute(
        f"INSERT INTO user_authenticators (user_id, secret_enc, version) VALUES ({bob}, decode('00', 'hex'), 1)",
        f"INSERT INTO authenticator_recovery_codes (user_id, code_hash) VALUES ({bob}, 'h2')",
    )

    scratch.migrate("downgrade", _BEFORE)

    assert scratch.rows("SELECT user_id, totp_version, totp_last_step FROM admin_accounts") == [(ada, 3, 42)]
    assert _opens(scratch.rows("SELECT totp_secret_enc FROM admin_accounts")[0][0], ada)
    assert scratch.rows("SELECT user_id, code_hash FROM admin_recovery_codes") == [(ada, "h1")]
    assert not scratch.has_table("user_authenticators")

    scratch.migrate("upgrade", _AFTER)
    assert scratch.scalars("SELECT version FROM user_authenticators") == [3]


def test_an_admin_without_an_authenticator_keeps_its_version(scratch):
    scratch.migrate("upgrade", _BEFORE)
    mod = _user(scratch, "mod")
    scratch.execute(
        f"INSERT INTO admin_accounts (user_id, role, totp_version, granted_at) VALUES ({mod}, 'moderator', 2, now())"
    )

    scratch.migrate("upgrade", _AFTER)

    assert scratch.rows("SELECT user_id, secret_enc, version FROM user_authenticators") == [(mod, None, 2)]
