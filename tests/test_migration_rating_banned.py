#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/09 12:00:00.000000
Revised: 2026/12/09 12:00:00.000000

Migration ebf19d9add86: ratings by a banned account leave the title totals and
the episode aggregates. The upgrade recounts without them, a ban or unban moves
the owner's ratings, and the downgrade puts back the every-owner triggers and
recounts. Runs the real alembic history in child processes against a throwaway
schema.
"""

import pytest

pytestmark = pytest.mark.regression

_BEFORE = "2b8d5f0c7e13"
_AFTER = "ebf19d9add86"
_TITLE_TOTALS = "SELECT rating_sum, rating_count FROM titles WHERE id = {title}"
_EPISODE_TOTALS = (
    "SELECT rating_sum, rating_count FROM episode_rating_aggregates "
    "WHERE title_id = {title} AND season = 1 AND episode = 1"
)


def _totals(scratch, title: int) -> tuple:
    """(title rating_sum, rating_count, episode rating_sum, rating_count) for one title and episode."""
    (title_row,) = scratch.rows(_TITLE_TOTALS.format(title=title))
    (episode_row,) = scratch.rows(_EPISODE_TOTALS.format(title=title))
    return (*title_row, *episode_row)


def test_a_banned_owners_ratings_leave_the_totals_until_unbanned(scratch):
    scratch.migrate("upgrade", _BEFORE)
    title = scratch.insert("titles", media_type="film", title="Heat", runtime_minutes=120)
    kept = scratch.insert("users", username="kept", email="kept@example.com", password_hash="x", banned=False)
    banned = scratch.insert("users", username="banned", email="banned@example.com", password_hash="x", banned=True)
    kept_item = scratch.insert("media_items", user_id=kept, title_id=title, status="completed", rating=80)
    banned_item = scratch.insert("media_items", user_id=banned, title_id=title, status="completed", rating=60)
    scratch.insert("episode_watches", media_item_id=kept_item, season=1, episode=1, rating=50)
    scratch.insert("episode_watches", media_item_id=banned_item, season=1, episode=1, rating=30)
    assert _totals(scratch, title) == (140, 2, 80, 2)

    scratch.migrate("upgrade", _AFTER)
    assert _totals(scratch, title) == (80, 1, 50, 1)

    scratch.execute("UPDATE users SET banned = false WHERE username = 'banned'")
    assert _totals(scratch, title) == (140, 2, 80, 2)
    scratch.execute("UPDATE users SET banned = true WHERE username = 'kept'")
    assert _totals(scratch, title) == (60, 1, 30, 1)

    scratch.migrate("downgrade", _BEFORE)
    assert _totals(scratch, title) == (140, 2, 80, 2)
    scratch.migrate("upgrade", _AFTER)
    assert _totals(scratch, title) == (60, 1, 30, 1)
