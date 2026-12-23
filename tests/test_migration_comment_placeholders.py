#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/23 12:36:18.418625
Revised: 2026/12/23 12:36:18.418625

Migration 5e2a9d74c1b8: a comment may lose its author and stay as a placeholder. The way
down deletes the placeholders with everything beneath them, reactions included, and keeps
the rest. Runs the real alembic history in child processes against a throwaway schema.
"""

from datetime import UTC, datetime

import pytest

pytestmark = pytest.mark.regression

_BEFORE = "4b7d1c92e6a0"
_AFTER = "5e2a9d74c1b8"


def test_placeholders_come_with_the_upgrade_and_go_with_the_downgrade(scratch):
    scratch.migrate("upgrade", _AFTER)
    user_id = scratch.insert("users", username="ana", username_key="ana", email="ana@example.com", password_hash="x")
    title_id = scratch.insert("titles", media_type="film", title="Heat", title_key="heat")
    now = datetime.now(UTC)
    gone = scratch.insert("comments", user_id=None, title_id=title_id, text="", created_at=now)
    reply = scratch.insert("comments", user_id=user_id, parent_id=gone, text="reply", created_at=now)
    kept = scratch.insert("comments", user_id=user_id, title_id=title_id, text="kept", created_at=now)
    scratch.execute(f"INSERT INTO comment_likes (comment_id, user_id, value) VALUES ({reply}, {user_id}, 1)")

    scratch.migrate("downgrade", _BEFORE)

    assert scratch.rows("SELECT id, user_id, text FROM comments") == [(kept, user_id, "kept")]
    assert scratch.rows("SELECT count(*) FROM comment_likes") == [(0,)]
    nullable = "SELECT is_nullable FROM information_schema.columns WHERE table_name = 'comments' " + (
        "AND column_name = 'user_id' AND table_schema = current_schema()"
    )
    assert scratch.rows(nullable) == [("NO",)]
