#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 11:05:00.000000
Revised: 2026/12/07 15:39:17.256974

Migration 9cd265b31149 (item 66): existing watches keep no place; the place and
service columns and their check accept only the combinations the rule allows;
downgrade removes the columns, the table and the enum, and upgrade again works.
Runs the real alembic history in child processes against a throwaway schema.
"""

from datetime import UTC, datetime

import pytest
from sqlalchemy.exc import IntegrityError

pytestmark = pytest.mark.regression

_BEFORE = "78e8c2a94e02"
_AFTER = "9cd265b31149"


def test_place_columns_check_and_downgrade_round_trip(scratch):
    scratch.migrate("upgrade", _BEFORE)
    user_id = scratch.insert("users", username="place", email="place@example.com", password_hash="x")
    title_id = scratch.insert("titles", media_type="tv_show", title="Place", title_key="place")
    item_id = scratch.insert("media_items", user_id=user_id, title_id=title_id, status="watching")
    scratch.insert("episode_watches", media_item_id=item_id, season=1, episode=1, watched_at=datetime.now(UTC))

    scratch.migrate("upgrade", _AFTER)
    assert scratch.rows("SELECT place, provider_id FROM episode_watches") == [(None, None)]
    scratch.execute(
        "INSERT INTO streaming_providers (id, name) VALUES (8901, 'Migrated')",
        "UPDATE episode_watches SET place = 'streaming', provider_id = 8901",
        "UPDATE episode_watches SET place = 'cinema', provider_id = NULL",
    )
    for bad in (
        "UPDATE episode_watches SET place = 'streaming', provider_id = NULL",
        "UPDATE episode_watches SET place = 'cinema', provider_id = 8901",
    ):
        with pytest.raises(IntegrityError):
            scratch.execute(bad)

    scratch.migrate("downgrade", _BEFORE)
    assert "place" not in scratch.columns("episode_watches")
    assert not scratch.has_table("streaming_providers")
    assert not scratch.has_type("watchplace")

    scratch.migrate("upgrade", _AFTER)
    assert scratch.scalars("SELECT count(*) FROM episode_watches") == [1]
