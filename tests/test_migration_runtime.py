#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 09:38:59.437262
Revised: 2026/12/07 15:39:16.741581

Migration e3a7c5b2d9f4 (item 62): the episodes that exist when it runs get the
runtime their cached TMDB season page gives, when that is positive; a page
without an episodes list, an episode without a runtime and a zero runtime all
stay empty. Downgrade drops the column and upgrade again refills it from the
same cache. Runs the real alembic history in child processes against a
throwaway schema.
"""

from datetime import UTC, datetime

import pytest

pytestmark = pytest.mark.regression

_BEFORE = "d4f1a8c3e9b2"
_AFTER = "e3a7c5b2d9f4"


def _season_page(episodes: object) -> dict:
    return {"episodes": episodes}


def test_cached_season_pages_fill_runtimes_and_downgrade_then_upgrade_refills(scratch):
    scratch.migrate("upgrade", _BEFORE)
    show_id = scratch.insert("titles", media_type="tv_show", title="Old Show", title_key="old show")
    bare_id = scratch.insert("titles", media_type="tv_show", title="Bare", title_key="bare")
    for number in (1, 2, 3, 4):
        scratch.insert("episodes", title_id=show_id, season=1, episode_number=number)
    scratch.insert("episodes", title_id=bare_id, season=1, episode_number=1)
    runtimes = [{"episode_number": n, "runtime": r} for n, r in ((1, 42), (2, None), (3, 0), (4, 44.6))]
    for title_id, payload in ((show_id, _season_page(runtimes)), (bare_id, {"name": "no episodes list"})):
        scratch.insert(
            "tmdb_cache", title_id=title_id, kind="season", season=1, language="en", payload=payload,
            fetched_at=datetime.now(UTC),
        )  # fmt: skip

    scratch.migrate("upgrade", _AFTER)
    stored = scratch.rows("SELECT title_id, episode_number, runtime_minutes FROM episodes ORDER BY 1, 2")
    assert [row[1:] for row in stored if row[0] == show_id] == [(1, 42), (2, None), (3, None), (4, 45)]
    assert [row[1:] for row in stored if row[0] == bare_id] == [(1, None)]

    scratch.migrate("downgrade", _BEFORE)
    assert "runtime_minutes" not in scratch.columns("episodes")

    scratch.migrate("upgrade", _AFTER)
    refilled = "SELECT runtime_minutes FROM episodes WHERE title_id = :t ORDER BY episode_number"
    assert scratch.scalars(refilled, t=show_id) == [42, None, None, 45]
