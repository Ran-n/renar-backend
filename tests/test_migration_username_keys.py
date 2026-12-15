#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/09 15:39:03.348307
Revised: 2026/12/09 15:45:41.285544

Migration 872c8f8d95b8 (username keys): every account and released name gets
its key, the database then refuses a second account with the same key, two
accounts that already share one stop the upgrade with their names and change
nothing, and downgrade drops the columns.
"""

import pytest
from sqlalchemy.exc import IntegrityError

pytestmark = pytest.mark.regression

_BEFORE = "d4e7a1c09b52"
_AFTER = "872c8f8d95b8"


def test_keys_are_filled_then_enforced_and_downgrade_drops_them(scratch):
    scratch.migrate("upgrade", _BEFORE)
    scratch.insert("users", username="Alice", email="alice@example.com", password_hash="x")
    scratch.insert("users", username="b0b ", email="bob@example.com", password_hash="x")
    scratch.insert("released_usernames", username="CAROL")

    scratch.migrate("upgrade", _AFTER)

    assert scratch.rows("SELECT username, username_key FROM users ORDER BY id") == [("Alice", "alice"), ("b0b ", "bob")]
    assert scratch.scalars("SELECT username_key FROM released_usernames") == ["carol"]
    with pytest.raises(IntegrityError):
        scratch.insert("users", username="ALICE", username_key="alice", email="a2@example.com", password_hash="x")

    scratch.migrate("downgrade", _BEFORE)
    assert "username_key" not in scratch.columns("users")
    assert "username_key" not in scratch.columns("released_usernames")
    scratch.migrate("upgrade", _AFTER)
    assert scratch.scalars("SELECT username_key FROM users ORDER BY id") == ["alice", "bob"]


def test_an_empty_database_upgrades(scratch):
    scratch.migrate("upgrade", _AFTER)
    assert "username_key" in scratch.columns("users")


def test_accounts_that_share_a_key_stop_the_upgrade_and_change_nothing(scratch):
    scratch.migrate("upgrade", _BEFORE)
    first = scratch.insert("users", username="Bob", email="first@example.com", password_hash="x")
    second = scratch.insert("users", username="BOB", email="second@example.com", password_hash="x")

    with pytest.raises(AssertionError, match=rf"Bob \(id {first}\), BOB \(id {second}\)"):
        scratch.migrate("upgrade", _AFTER)

    assert "username_key" not in scratch.columns("users")
    assert sorted(scratch.scalars("SELECT username FROM users")) == ["BOB", "Bob"]
