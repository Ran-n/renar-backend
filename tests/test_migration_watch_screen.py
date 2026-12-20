#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/20 17:56:46.543948
Revised: 2026/12/20 21:49:11.476750

Migration 4b7d1c92e6a0: a watch's one `place` becomes a screen and a platform. Nothing recorded is lost on the way
up, and the way down keeps what the old column can hold. Runs the real alembic history in child processes against a
throwaway schema.
"""

from datetime import UTC, datetime

import pytest

pytestmark = pytest.mark.regression

_BEFORE = "3c6a0e8f41b9"
_AFTER = "4b7d1c92e6a0"
_STREAMER = 8902
_OLD = [None, "streaming", "tv", "cinema", "disc", "file", "other"]
_PLACES = "SELECT place::text, provider_id FROM {} ORDER BY episode"
_SCREENS = "SELECT screen::text, provider_id FROM {} ORDER BY episode"
_TABLES = ("episode_watches", "watch_events")


def _seed(scratch) -> int:
    user_id = scratch.insert(
        "users", username="screen", username_key="screen", email="screen@example.com", password_hash="x"
    )
    title_id = scratch.insert("titles", media_type="tv_show", title="Screen", title_key="screen")
    item_id = scratch.insert("media_items", user_id=user_id, title_id=title_id, status="watching")
    scratch.execute(f"INSERT INTO streaming_providers (id, name) VALUES ({_STREAMER}, 'Streamer')")
    for episode, place in enumerate(_OLD, 1):
        where = {} if place is None else {"place": place}
        if place == "streaming":
            where["provider_id"] = _STREAMER
        for table in _TABLES:
            scratch.insert_old(
                table, media_item_id=item_id, season=1, episode=episode, watched_at=datetime.now(UTC), **where
            )
    return item_id


def test_every_old_place_becomes_a_screen_or_a_platform_and_back(scratch):
    scratch.migrate("upgrade", _BEFORE)
    item_id = _seed(scratch)
    before = scratch.rows(_PLACES.format("episode_watches"))

    scratch.migrate("upgrade", _AFTER)
    for table in _TABLES:
        assert scratch.rows(_SCREENS.format(table)) == [
            (None, None),
            (None, _STREAMER),
            ("tv", None),
            ("cinema", None),
            (None, 1_000_002),
            (None, 1_000_003),
            (None, 1_000_008),
        ]
    assert not scratch.has_type("watchplace")

    scratch.migrate("downgrade", _BEFORE)
    for table in _TABLES:
        assert scratch.rows(_PLACES.format(table)) == before
    assert not scratch.has_type("watchscreen")

    scratch.migrate("upgrade", _AFTER)
    both = {"screen": "tv", "provider_id": _STREAMER}
    phone = {"screen": "phone"}
    for episode, where in ((8, both), (9, phone)):
        scratch.insert(
            "episode_watches", media_item_id=item_id, season=1, episode=episode, watched_at=datetime.now(UTC), **where
        )
    scratch.migrate("downgrade", _BEFORE)
    assert scratch.rows(_PLACES.format("episode_watches"))[-2:] == [("streaming", _STREAMER), ("other", None)]
