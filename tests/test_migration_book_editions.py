#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 06:08:33.273942
Revised: 2026/12/10 06:27:23.986772

Migrations 033209cf2ffb (title_adaptations, item 75) and d81368c5a387
(editions, item 76): upgrading keeps every library entry; an edition can
then be stored and chosen, its ISBN-13 is unique, an entry's edition is
emptied when the edition goes and a title takes its editions and links with
it; the downgrades drop the new tables, columns and types, and the upgrades
run again cleanly. Runs the real alembic history in child processes against
a throwaway schema.
"""

import pytest

pytestmark = pytest.mark.regression

_BEFORE = "7a1b1bf45f01"
_LINKS = "033209cf2ffb"
_AFTER = "d81368c5a387"


def _link(source: int, adaptation: int) -> str:
    return (
        "INSERT INTO title_adaptations (source_title_id, adaptation_title_id, match, fetched_at) "
        f"VALUES ({source}, {adaptation}, 'direct', now())"
    )


def _reader_of_a_book(scratch) -> tuple[int, int]:
    user = scratch.insert("users", username="ada", username_key="ada", email="ada@example.com", password_hash="x")
    book = scratch.insert("titles", media_type="book", title="Emma", openlibrary_work_id="OL66562W", title_key=None)
    entry = scratch.insert("media_items", user_id=user, title_id=book, status="watching", pages_read=40)
    return book, entry


def test_editions_come_and_go_and_entries_stay(scratch):
    scratch.migrate("upgrade", _BEFORE)
    book, entry = _reader_of_a_book(scratch)

    scratch.migrate("upgrade", _AFTER)

    assert scratch.rows("SELECT id, pages_read, edition_id, edition_source FROM media_items") == [
        (entry, 40, None, None)
    ]
    edition = scratch.insert("editions", title_id=book, openlibrary_edition_id="OL1M", isbn_13="9780141439518")
    scratch.execute(f"UPDATE media_items SET edition_id = {edition}, edition_source = 'isbn' WHERE id = {entry}")
    film = scratch.insert("titles", media_type="film", title="Emma", tmdb_id=137, title_key=None)
    scratch.execute(_link(book, film))

    scratch.migrate("downgrade", _BEFORE)

    assert scratch.rows("SELECT id, pages_read FROM media_items") == [(entry, 40)]
    assert not scratch.has_table("editions") and not scratch.has_table("title_adaptations")
    assert not {"edition_id", "edition_source"} & set(scratch.columns("media_items"))
    assert "adaptations_checked_at" not in scratch.columns("titles")
    assert not scratch.has_type("editionsource") and not scratch.has_type("adaptationmatch")

    scratch.migrate("upgrade", _AFTER)
    assert scratch.has_type("editionsource")


def test_an_isbn_is_one_edition_and_a_gone_edition_empties_the_entry(scratch):
    scratch.migrate("upgrade", _AFTER)
    book, entry = _reader_of_a_book(scratch)
    edition = scratch.insert("editions", title_id=book, openlibrary_edition_id="OL1M", isbn_13="9780141439518")
    with pytest.raises(Exception, match="editions_isbn_13_key"):
        scratch.insert("editions", title_id=book, openlibrary_edition_id="OL2M", isbn_13="9780141439518")
    with pytest.raises(Exception, match="ck_edition_page_count_positive"):
        scratch.insert("editions", title_id=book, openlibrary_edition_id="OL3M", page_count=0)
    scratch.execute(f"UPDATE media_items SET edition_id = {edition}, edition_source = 'picked' WHERE id = {entry}")
    scratch.execute(f"DELETE FROM editions WHERE id = {edition}")
    assert scratch.rows("SELECT edition_id FROM media_items") == [(None,)]
    scratch.insert("editions", title_id=book, openlibrary_edition_id="OL4M")
    scratch.execute("DELETE FROM media_items", f"DELETE FROM titles WHERE id = {book}")
    assert scratch.scalars("SELECT count(*) FROM editions") == [0]


def test_a_screen_link_joins_two_titles_once(scratch):
    scratch.migrate("upgrade", _LINKS)
    book, _ = _reader_of_a_book(scratch)
    with pytest.raises(Exception, match="ck_title_adaptation_two_titles"):
        scratch.execute(_link(book, book))
