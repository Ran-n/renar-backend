#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/23 14:54:27.148526
Revised: 2026/12/23 15:00:47.247913

Migration 6c1e8a3b5d92: the badge tables and the two premium switches come and
go, and one tier can't be stored twice even without a title. Runs the real
alembic history in child processes against a throwaway schema.
"""

import pytest
from sqlalchemy.exc import IntegrityError

pytestmark = pytest.mark.regression

_BEFORE = "2f7b9c4d1e65"
_AFTER = "6c1e8a3b5d92"
_TABLES = ("user_badges", "user_streaks")


def test_the_tables_come_and_go_and_a_tier_is_stored_once(scratch):
    scratch.migrate("upgrade", _AFTER)
    assert all(scratch.has_table(table) for table in _TABLES)
    assert "premium_badge_showcase_enabled" in scratch.columns("site_settings")
    user_id = scratch.insert("users", username="ana", username_key="ana", email="ana@example.com", password_hash="x")
    give = f"INSERT INTO user_badges (user_id, badge_code, tier, earned_at) VALUES ({user_id}, 'finale', 1, now())"
    scratch.execute(give)
    with pytest.raises(IntegrityError, match="uq_user_badge_tier"):
        scratch.execute(give)

    scratch.migrate("downgrade", _BEFORE)
    assert not any(scratch.has_table(table) for table in _TABLES)
    assert "premium_badge_progress_enabled" not in scratch.columns("site_settings")
