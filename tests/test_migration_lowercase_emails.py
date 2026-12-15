#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/08 18:02:59.879081
Revised: 2026/12/14 04:36:22.574984

Migration 95aea857ab64: stored e-mail addresses become lower-case and trimmed
(the form sign-in looks for), a clash between two accounts stops the
migration with their names and changes nothing, and afterwards the database
refuses any address that isn't in that form. Runs the real alembic history in
child processes against a throwaway schema.
"""

import pytest
from sqlalchemy.exc import IntegrityError

pytestmark = pytest.mark.regression

_BEFORE = "9cd265b31149"
_AFTER = "95aea857ab64"


def test_addresses_are_normalized_and_then_enforced(scratch):
    scratch.migrate("upgrade", _BEFORE)
    scratch.insert("users", username="old", email=" Old.Account@Example.COM ", password_hash="x")
    scratch.insert(
        "users", username="moving", email="moving@example.com", pending_email="New@Example.com", password_hash="x"
    )

    scratch.migrate("upgrade", _AFTER)

    assert scratch.rows("SELECT username, email, pending_email FROM users ORDER BY username") == [
        ("moving", "moving@example.com", "new@example.com"),
        ("old", "old.account@example.com", None),
    ]
    for bad in (
        "UPDATE users SET email = 'Old.Account@example.com' WHERE username = 'old'",
        "UPDATE users SET email = ' old.account@example.com' WHERE username = 'old'",
        "UPDATE users SET pending_email = 'Next@example.com' WHERE username = 'moving'",
    ):
        with pytest.raises(IntegrityError):
            scratch.execute(bad)

    scratch.migrate("downgrade", _BEFORE)
    scratch.execute("UPDATE users SET email = 'Old.Account@example.com' WHERE username = 'old'")
    scratch.migrate("upgrade", _AFTER)
    assert scratch.scalars("SELECT email FROM users WHERE username = 'old'") == ["old.account@example.com"]


def test_two_accounts_that_would_share_an_address_stop_the_migration(scratch):
    scratch.migrate("upgrade", _BEFORE)
    scratch.insert("users", username="first", email="same@example.com", password_hash="x")
    scratch.insert("users", username="second", email="Same@Example.com", password_hash="x")

    with pytest.raises(AssertionError, match="first, second"):
        scratch.migrate("upgrade", _AFTER)

    assert sorted(scratch.scalars("SELECT email FROM users")) == ["Same@Example.com", "same@example.com"]


def test_the_downgrade_keeps_the_lowercased_addresses(scratch):
    """The downgrade drops the CHECKs so an older release can write addresses again;
    the lower-casing stays (it can't be undone, and no older code needs capitals back)."""
    scratch.migrate("upgrade", _BEFORE)
    scratch.insert("users", username="old", email=" Old.Account@Example.COM ", password_hash="x")
    scratch.migrate("upgrade", _AFTER)

    scratch.migrate("downgrade", _BEFORE)

    assert scratch.scalars("SELECT email FROM users WHERE username = 'old'") == ["old.account@example.com"]
