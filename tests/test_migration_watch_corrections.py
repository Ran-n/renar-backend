#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 09:40:50.687664
Revised: 2026/12/07 15:39:17.191542
"""

import pytest
from sqlalchemy import text

pytestmark = pytest.mark.regression

_BEFORE = "e3a7c5b2d9f4"
_AFTER = "bdf88cc997c5"


def _total(engine) -> int:
    with engine.connect() as conn:
        return conn.execute(text("SELECT total_watch_minutes FROM users")).scalar_one()


_CORRECTION_FUNCTIONS = (
    "SELECT count(*) FROM pg_proc p JOIN pg_namespace n ON n.oid = p.pronamespace WHERE n.nspname = :schema "
    "AND p.proname IN ('_watch_correction', '_row_correction', '_item_corrections', 'trg_episodes_correction')"
)


def test_corrections_are_installed_recomputed_and_removed_by_the_migration_pair(scratch):
    scratch.migrate("upgrade", _BEFORE)
    user_id = scratch.insert("users", username="corr", email="corr@example.com", password_hash="x")
    title_id = scratch.insert(
        "titles", media_type="tv_show", title="Corr", title_key="corr", runtime_minutes=50, total_episodes=2
    )
    scratch.insert("episodes", title_id=title_id, season=1, episode_number=1, runtime_minutes=60)
    scratch.insert("episodes", title_id=title_id, season=1, episode_number=2)
    item_id = scratch.insert("media_items", user_id=user_id, title_id=title_id, status="watching", episodes_watched=2)
    for episode in (1, 2):
        scratch.insert("episode_watches", media_item_id=item_id, season=1, episode=episode)
    assert _total(scratch.engine) == 2 * 50  # base before the migration: both episodes at the show's runtime

    scratch.migrate("upgrade", _AFTER)
    assert _total(scratch.engine) == 2 * 50 + (60 - 50)  # recomputed with the own runtime of episode 1
    scratch.execute("UPDATE episodes SET runtime_minutes = 70 WHERE episode_number = 1")
    assert _total(scratch.engine) == 2 * 50 + (70 - 50)  # the trigger follows a runtime change

    scratch.migrate("downgrade", _BEFORE)
    assert _total(scratch.engine) == 2 * 50  # downgrade recomputes the base only
    assert scratch.scalars(_CORRECTION_FUNCTIONS, schema=scratch.name) == [0]

    scratch.migrate("upgrade", _AFTER)
    assert _total(scratch.engine) == 2 * 50 + (70 - 50)
