#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/23 13:07:54.988466
Revised: 2026/12/23 13:58:21.418619

Migration b41d7e29c5a0 (testers): existing accounts aren't testers; downgrade
drops the list and the mark and upgrade brings both back empty.
"""

import pytest

pytestmark = pytest.mark.regression

_BEFORE = "8c3f1a6e2d97"
_AFTER = "b41d7e29c5a0"


def test_accounts_start_without_the_mark_and_downgrade_drops_it(scratch):
    scratch.migrate("upgrade", _BEFORE)
    scratch.insert("users", username="ada", username_key="ada", email="ada@example.com", password_hash="x")
    scratch.migrate("upgrade", _AFTER)
    assert scratch.scalars("SELECT tester_since FROM users") == [None]
    scratch.execute("INSERT INTO tester_invites (email, created_at) VALUES ('bea@example.com', now())")

    scratch.migrate("downgrade", _BEFORE)
    assert "tester_since" not in scratch.columns("users")
    assert scratch.scalars("SELECT to_regclass('tester_invites')") == [None]

    scratch.migrate("upgrade", _AFTER)
    assert scratch.scalars("SELECT count(*) FROM tester_invites") == [0]
