#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/23 13:31:10.964307
Revised: 2026/12/23 14:19:50.421103

Migration 2f7b9c4d1e65: entries gain the two popularity columns, unknown for those
already there; a title takes its vote count from TMDB's stored details, and only a
real number. The way down drops them. Runs the real alembic history in child
processes against a throwaway schema.
"""

import pytest

pytestmark = pytest.mark.regression

_BEFORE = "b41d7e29c5a0"
_AFTER = "2f7b9c4d1e65"


def _title(scratch, tmdb_id: int, details: dict | None) -> int:
    name = f"film {tmdb_id}"
    title_id = scratch.insert("titles", media_type="film", title=name, title_key=name, tmdb_id=tmdb_id)
    if details is not None:
        scratch.insert("tmdb_cache", title_id=title_id, kind="details", payload=details)
    return title_id


def test_titles_take_the_stored_count_and_entries_stay_unknown(scratch):
    scratch.migrate("upgrade", _BEFORE)
    user_id = scratch.insert("users", username="pop", username_key="pop", email="pop@example.com", password_hash="x")
    payloads = [{"vote_count": 120}, {"vote_count": "many"}, {"vote_count": -4}, {}, None]
    titles = [_title(scratch, n, payload) for n, payload in enumerate(payloads, 1)]
    scratch.insert("media_items", user_id=user_id, title_id=titles[0], status="watching")

    scratch.migrate("upgrade", _AFTER)
    votes = [row[0] for row in scratch.rows("SELECT tmdb_vote_count FROM titles ORDER BY id")]
    assert votes == [120, None, None, None, None]
    assert scratch.rows("SELECT renar_trackers_at_add, tmdb_votes_at_add FROM media_items") == [(None, None)]

    scratch.migrate("downgrade", _BEFORE)
    assert len(scratch.rows("SELECT id FROM media_items")) == 1
