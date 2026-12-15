#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 05:34:22.732341
Revised: 2026/12/10 05:34:22.732341

Migration 7a1b1bf45f01: books come back. Upgrading keeps every film and
show; a book with authors, a finished, rated and listed library entry, a
comment and a review can then be stored; the downgrade deletes the book with
all its rows, drops the new tables and columns and rebuilds the enum without
``book``, and the upgrade runs again cleanly. Runs the real alembic history
in child processes against a throwaway schema.
"""

from datetime import UTC, datetime

import pytest

pytestmark = pytest.mark.regression

_BEFORE = "a7c3e5f19d20"
_AFTER = "7a1b1bf45f01"
_NOW = datetime(2026, 12, 1, tzinfo=UTC)


def _user(scratch, name: str) -> int:
    return scratch.insert("users", username=name, username_key=name, email=f"{name}@example.com", password_hash="x")


def _book_with_everything(scratch, user: int) -> int:
    book = scratch.insert(
        "titles", media_type="book", title="Emma", openlibrary_work_id="OL66562W", page_count=474, title_key=None
    )
    author = scratch.insert("authors", openlibrary_author_id="OL21594A", name="Jane Austen")
    scratch.execute(f"INSERT INTO title_authors (title_id, author_id, position) VALUES ({book}, {author}, 0)")
    entry = scratch.insert(
        "media_items", user_id=user, title_id=book, status="completed", rating=90, pages_read=474, edition_pages=480
    )
    scratch.insert("watch_events", media_item_id=entry, rating=90, is_initial=True)
    listed = scratch.insert("lists", user_id=user, name="Classics")
    scratch.insert("list_items", list_id=listed, title_id=book, position=0)
    scratch.insert("comments", user_id=user, title_id=book, text="Lovely")
    scratch.insert("reviews", user_id=user, title_id=book, text="A long review", rating=90)
    return book


def test_books_come_and_go_and_films_and_shows_stay(scratch):
    scratch.migrate("upgrade", _BEFORE)
    ada = _user(scratch, "ada")
    film = scratch.insert_old("titles", media_type="film", title="Heat", tmdb_id=949, created_at=_NOW, updated_at=_NOW)
    show = scratch.insert_old(
        "titles", media_type="tv_show", title="Lost", tmdb_id=4607, created_at=_NOW, updated_at=_NOW
    )
    scratch.insert_old(
        "media_items",
        user_id=ada,
        title_id=film,
        status="completed",
        episodes_watched=0,
        is_favorite=False,
        created_at=_NOW,
        updated_at=_NOW,
    )

    scratch.migrate("upgrade", _AFTER)

    assert scratch.rows("SELECT id, media_type::text FROM titles ORDER BY id") == [(film, "film"), (show, "tv_show")]
    assert scratch.scalars("SELECT pages_read FROM media_items") == [0]
    _book_with_everything(scratch, ada)
    assert scratch.scalars("SELECT count(*) FROM titles WHERE media_type = 'book'") == [1]

    scratch.migrate("downgrade", _BEFORE)

    assert scratch.rows("SELECT id FROM titles ORDER BY id") == [(film,), (show,)]
    assert scratch.scalars("SELECT count(*) FROM media_items") == [1]
    for table in ("list_items", "comments", "reviews", "watch_events"):
        assert scratch.scalars(f"SELECT count(*) FROM {table}") == [0], table
    assert not scratch.has_table("authors") and not scratch.has_table("title_authors")
    assert not {"openlibrary_work_id", "page_count"} & set(scratch.columns("titles"))
    assert not {"pages_read", "edition_pages"} & set(scratch.columns("media_items"))
    labels = scratch.scalars("SELECT unnest(enum_range(NULL::mediatype))::text")
    assert labels == ["film", "tv_show"]

    scratch.migrate("upgrade", _AFTER)
    assert "book" in scratch.scalars("SELECT unnest(enum_range(NULL::mediatype))::text")


def test_a_work_is_one_title_per_media_type(scratch):
    scratch.migrate("upgrade", _AFTER)
    scratch.insert("titles", media_type="book", title="Emma", openlibrary_work_id="OL66562W")
    with pytest.raises(Exception, match="uq_title_openlibrary"):
        scratch.insert("titles", media_type="book", title="Emma again", openlibrary_work_id="OL66562W")
    with pytest.raises(Exception, match="ck_title_page_count_positive"):
        scratch.insert("titles", media_type="book", title="Empty", page_count=0)
