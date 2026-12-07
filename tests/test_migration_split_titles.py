#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/07 16:09:22.210650
Revised: 2026/12/07 16:17:47.674520

Migrations c3a9f1d7e824 (media_items split into shared titles) and
a1f4e9c30b77 (genres, comments and user counters normalized) both ways, with
rows in place: their steps live in named helpers since the clean-code limits,
and this runs every one of them, downgrades included, which nothing else
does.
"""

from datetime import UTC, datetime

import pytest

pytestmark = pytest.mark.regression

_BEFORE_SPLIT = "2b07a12077a1"
_SPLIT = "c3a9f1d7e824"
_BEFORE_NORMALIZE = "148493887b66"
_NORMALIZE = "a1f4e9c30b77"
_AT = datetime(2026, 7, 1, tzinfo=UTC)
_STAMPS = {"created_at": _AT, "updated_at": _AT}


def _user(scratch, name: str) -> int:
    return scratch.insert_old("users", username=name, email=f"{name}@example.com", password_hash="x", created_at=_AT)


def _item(scratch, user_id: int, **values) -> None:
    flags = {"status": "watching", "episodes_watched": 0, "is_favorite": False}
    scratch.insert_old("media_items", user_id=user_id, **flags, **_STAMPS, **values)


def test_the_title_split_moves_rows_both_ways(scratch):
    scratch.migrate("upgrade", _BEFORE_SPLIT)
    for name in ("ann", "bob"):  # two entries of one film share one title after the split
        _item(scratch, _user(scratch, name), media_type="film", title="Heat", tmdb_id=949)
    _item(scratch, _user(scratch, "cy"), media_type="tv_show", title=" Dark ")

    scratch.migrate("upgrade", _SPLIT)
    assert scratch.rows("SELECT title, tmdb_id, title_key FROM titles ORDER BY title") == [
        (" Dark ", None, "dark"),
        ("Heat", 949, None),
    ]
    assert scratch.scalars("SELECT count(DISTINCT title_id) FROM media_items") == [2]

    scratch.migrate("downgrade", _BEFORE_SPLIT)
    assert not scratch.has_table("titles")
    assert sorted(scratch.rows("SELECT title, tmdb_id FROM media_items")) == [
        (" Dark ", None),
        ("Heat", 949),
        ("Heat", 949),
    ]


def test_the_normalization_moves_rows_both_ways(scratch):
    scratch.migrate("upgrade", _BEFORE_NORMALIZE)
    user_id = _user(scratch, "mig")
    scratch.insert_old("titles", media_type="film", tmdb_id=949, title="Heat", genres="Crime, Drama", **_STAMPS)
    said = {"user_id": user_id, "created_at": _AT}
    scratch.insert_old("comments", **said, media_type="film", tmdb_id=949, text="tracked")
    scratch.insert_old("comments", **said, media_type="book", title_key="dune", text="untracked")

    scratch.migrate("upgrade", _NORMALIZE)
    assert scratch.scalars("SELECT name FROM genres ORDER BY name") == ["Crime", "Drama"]
    assert scratch.scalars("SELECT count(*) FROM comments WHERE title_id IS NULL") == [0]
    assert "login_count" not in scratch.columns("users")

    scratch.migrate("downgrade", _BEFORE_NORMALIZE)
    assert not scratch.has_table("genres")
    assert scratch.scalars("SELECT genres FROM titles WHERE tmdb_id = 949") == ["Crime, Drama"]
    assert sorted(scratch.rows("SELECT media_type::text, tmdb_id, title_key, text FROM comments")) == [
        ("book", None, "dune", "untracked"),
        ("film", 949, None, "tracked"),
    ]
    assert scratch.rows("SELECT login_count, request_count FROM users") == [(0, 0)]
