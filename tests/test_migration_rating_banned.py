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
_TOTALS = "SELECT rating_sum, rating_count FROM titles WHERE id = {title}"


def _film_totals(scratch, title: int) -> tuple:
    (row,) = scratch.rows(_TOTALS.format(title=title))
    return tuple(row)


def test_a_banned_owners_ratings_leave_the_totals_until_unbanned(scratch):
    scratch.migrate("upgrade", _BEFORE)
    title = scratch.insert("titles", media_type="film", title="Heat", runtime_minutes=120)
    kept = scratch.insert("users", username="kept", email="kept@example.com", password_hash="x", banned=False)
    banned = scratch.insert("users", username="banned", email="banned@example.com", password_hash="x", banned=True)
    scratch.insert("media_items", user_id=kept, title_id=title, status="completed", rating=80)
    scratch.insert("media_items", user_id=banned, title_id=title, status="completed", rating=60)
    assert _film_totals(scratch, title) == (140, 2)

    scratch.migrate("upgrade", _AFTER)
    assert _film_totals(scratch, title) == (80, 1)

    scratch.execute("UPDATE users SET banned = false WHERE username = 'banned'")
    assert _film_totals(scratch, title) == (140, 2)
    scratch.execute("UPDATE users SET banned = true WHERE username = 'kept'")
    assert _film_totals(scratch, title) == (60, 1)

    scratch.migrate("downgrade", _BEFORE)
    assert _film_totals(scratch, title) == (140, 2)
    scratch.migrate("upgrade", _AFTER)
    assert _film_totals(scratch, title) == (60, 1)
