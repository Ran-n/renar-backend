#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/23 13:25:43.041321
Revised: 2026/12/23 13:25:43.041321

Migration 8c3f1a6e2d97: library entries gain the edition an import left waiting,
empty for every entry there is, and the way down only drops it. Runs the real
alembic history in child processes against a throwaway schema.
"""

import pytest

pytestmark = pytest.mark.regression

_BEFORE = "5e2a9d74c1b8"
_AFTER = "8c3f1a6e2d97"


def test_entries_keep_everything_both_ways(scratch):
    scratch.migrate("upgrade", _BEFORE)
    user_id = scratch.insert("users", username="ed", username_key="ed", email="ed@example.com", password_hash="x")
    title_id = scratch.insert("titles", media_type="book", title="Emma", title_key="emma")
    item_id = scratch.insert("media_items", user_id=user_id, title_id=title_id, status="watching")

    scratch.migrate("upgrade", _AFTER)
    assert scratch.rows("SELECT id, wanted_edition_id FROM media_items") == [(item_id, None)]

    scratch.migrate("downgrade", _BEFORE)
    assert scratch.rows("SELECT id, title_id FROM media_items") == [(item_id, title_id)]
