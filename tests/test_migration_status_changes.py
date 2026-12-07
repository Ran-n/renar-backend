#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 08:46:06.436300
Revised: 2026/12/07 15:39:16.868964

Migration 5a1c9e7d3b20 (item 58): the entries that exist when it runs get
exactly one dateless status row each, the trigger it adds records later
changes, and downgrade then upgrade again works. Runs the real alembic
history in child processes against a throwaway schema, with data inserted
between the steps.
"""

import pytest

pytestmark = pytest.mark.regression

_BEFORE = "c9630a089934"
_AFTER = "5a1c9e7d3b20"


def test_existing_entries_get_one_dateless_row_and_the_trigger_records_later_changes(scratch):
    scratch.migrate("upgrade", _BEFORE)
    user_id = scratch.insert("users", username="mig", email="mig@example.com", password_hash="x")
    title_id = scratch.insert("titles", media_type="film", title="Old Film", title_key="old film")
    scratch.insert("media_items", user_id=user_id, title_id=title_id, status="watching")

    scratch.migrate("upgrade", _AFTER)
    assert scratch.rows("SELECT status::text, changed_at FROM status_changes") == [("watching", None)]
    scratch.execute("UPDATE media_items SET status = 'dropped'")
    later = scratch.rows("SELECT status::text, changed_at IS NOT NULL FROM status_changes ORDER BY id")
    assert later == [("watching", False), ("dropped", True)]

    scratch.migrate("downgrade", _BEFORE)
    scratch.migrate("upgrade", _AFTER)
    assert scratch.scalars("SELECT count(*) FROM status_changes") == [1]
