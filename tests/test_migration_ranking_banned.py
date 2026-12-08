#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/08 18:06:43.736399
Revised: 2026/12/08 18:06:43.736399

Migration 2b8d5f0c7e13: the users counter leaves banned accounts out. The
upgrade recounts, bans and unbans move the counter, and the downgrade puts
back the confirmed-only count. Runs the real alembic history in child
processes against a throwaway schema.
"""

import pytest

pytestmark = pytest.mark.regression

_BEFORE = "95aea857ab64"
_AFTER = "2b8d5f0c7e13"


def test_banned_accounts_leave_the_count_and_the_downgrade_restores_it(scratch):
    scratch.migrate("upgrade", _BEFORE)
    for name, banned in (("kept", False), ("banned", True)):
        scratch.insert("users", username=name, email=f"{name}@example.com", password_hash="x", banned=banned)
    scratch.execute("UPDATE users SET email_confirmed = true")
    assert scratch.scalars("SELECT total_users FROM app_counters") == [2]

    scratch.migrate("upgrade", _AFTER)
    assert scratch.scalars("SELECT total_users FROM app_counters") == [1]
    scratch.execute("UPDATE users SET banned = true WHERE username = 'kept'")
    assert scratch.scalars("SELECT total_users FROM app_counters") == [0]
    scratch.execute("UPDATE users SET banned = false")
    assert scratch.scalars("SELECT total_users FROM app_counters") == [2]

    scratch.execute("UPDATE users SET banned = true WHERE username = 'banned'")
    scratch.migrate("downgrade", _BEFORE)
    assert scratch.scalars("SELECT total_users FROM app_counters") == [2]
    scratch.migrate("upgrade", _AFTER)
    assert scratch.scalars("SELECT total_users FROM app_counters") == [1]
