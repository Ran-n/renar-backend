#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 20:38:09.375427
Revised: 2026/12/10 20:38:09.375427

Migration 5b0083daab16 (item 84): upgrading keeps every title and adds
``titles.last_seen_at`` and ``title_redirects``; a redirect's target goes
with its survivor; the downgrade drops both and the upgrade runs again
cleanly. Runs the real alembic history in child processes against a
throwaway schema.
"""

import pytest

pytestmark = pytest.mark.regression

_BEFORE = "d81368c5a387"
_AFTER = "5b0083daab16"


def test_redirects_and_last_seen_come_and_go_and_titles_stay(scratch):
    scratch.migrate("upgrade", _BEFORE)
    heat = scratch.insert("titles", media_type="film", tmdb_id=949, title="Heat", title_key=None)

    scratch.migrate("upgrade", _AFTER)

    assert scratch.rows("SELECT id, title FROM titles") == [(heat, "Heat")]
    assert "last_seen_at" in scratch.columns("titles")
    assert scratch.has_table("title_redirects")
    scratch.execute(f"INSERT INTO title_redirects (old_id, new_id) VALUES (5, {heat})")
    scratch.execute(f"DELETE FROM titles WHERE id = {heat}")
    assert scratch.rows("SELECT old_id FROM title_redirects") == []

    scratch.migrate("downgrade", _BEFORE)

    assert not scratch.has_table("title_redirects")
    assert "last_seen_at" not in scratch.columns("titles")
    assert scratch.rows("SELECT id, title FROM titles") == []

    scratch.migrate("upgrade", _AFTER)

    assert scratch.has_table("title_redirects") and "last_seen_at" in scratch.columns("titles")
