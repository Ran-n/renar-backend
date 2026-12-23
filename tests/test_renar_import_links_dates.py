#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/23 13:25:43.454477
Revised: 2026/12/23 13:25:43.454477

The smaller parts of a Renar import: an entry's link and the date it was added,
when a block was made, and a book's edition while Open Library is down.
"""

from datetime import UTC, datetime

import httpx
import pytest
from _openlibrary_helpers import WORK
from _renar_archive import archive, film, run_import

from renar_backend import books_periodic
from renar_backend.constants import ENTRY_URL_MAX
from renar_backend.database import SessionLocal
from renar_backend.models import EditionSource, LibraryEntry, User, UserBlock
from renar_backend.users import export_library

pytestmark = pytest.mark.regression

_ADDED = "2026-08-01T09:30:00+00:00"
_EDITION = {
    "key": "/books/OL1M",
    "works": [{"key": f"/works/{WORK}"}],
    "number_of_pages": 432,
    "isbn_13": ["9780141439518"],
}


def _entry(user_id: int) -> LibraryEntry:
    with SessionLocal() as db:
        entry = db.query(LibraryEntry).filter(LibraryEntry.user_id == user_id).one()
        _ = entry.edition
        return entry


def _row(**fields) -> dict:
    return film("Heat", status="watching", **fields)


def test_an_entry_already_there_gains_a_link_but_keeps_its_date(alice):
    user_id = alice[0]["id"]
    run_import(user_id, archive(library=[_row()]))
    added = _entry(user_id).created_at
    summary = run_import(user_id, archive(library=[_row(url="https://example.org/a", added_at=_ADDED)]))
    assert (_entry(user_id).url, _entry(user_id).created_at) == ("https://example.org/a", added)
    assert summary["library_updated"] == 1
    run_import(user_id, archive(library=[_row(url="https://example.org/b")]))
    assert _entry(user_id).url == "https://example.org/a"


@pytest.mark.parametrize("url", ["https://example.org/" + "a" * ENTRY_URL_MAX, 7, ["x"]])
def test_an_unusable_link_is_left_out(alice, url):
    run_import(alice[0]["id"], archive(library=[_row(url=url)]))
    assert _entry(alice[0]["id"]).url is None


@pytest.mark.parametrize("added", ["2999-01-01T00:00:00+00:00", "yesterday", None])
def test_an_unusable_added_date_is_the_import_time(alice, added):
    before = datetime.now(UTC)
    run_import(alice[0]["id"], archive(library=[_row(added_at=added)]))
    assert before <= _entry(alice[0]["id"]).created_at <= datetime.now(UTC)


def test_a_block_keeps_the_date_it_was_made(alice, bob):
    social = {"blocked_users": [{"username": "bob", "blocked_at": _ADDED}]}
    run_import(alice[0]["id"], archive(social=social))
    with SessionLocal() as db:
        assert db.query(UserBlock).one().created_at == datetime.fromisoformat(_ADDED)


# ---------- editions while Open Library is down ----------


def _book(source: str = "isbn") -> dict:
    edition = {"source": "editions", "ref": "OL1M", "isbn_13": "9780141439518"}
    title = {"source": "books", "ref": WORK, "title": "Pride and Prejudice", "year": 1813}
    return {**title, "status": "watching", "edition": edition, "edition_source": source}


@pytest.fixture
def library(fake_openlibrary):
    fake_openlibrary.record_work()
    fake_openlibrary.json["/books/OL1M.json"] = _EDITION
    fake_openlibrary.json[f"/works/{WORK}/editions.json"] = {"entries": []}
    return fake_openlibrary


def _guess() -> int:
    with SessionLocal() as db:
        return books_periodic.guess_missing_editions(db)


def test_a_chosen_edition_waits_for_open_library(alice, library):
    user_id = alice[0]["id"]
    library.error = httpx.ConnectError("down")
    run_import(user_id, archive(library=[_book()]))
    assert (_entry(user_id).edition_id, _entry(user_id).wanted_edition_id) == (None, "OL1M")
    assert run_import(user_id, archive(library=[_book()]))["library_updated"] == 0
    with SessionLocal() as db:  # exported again meanwhile, it is still named
        entries = export_library.library(export_library.library_entries(db.get(User, user_id), db))
    assert entries[0]["edition"] == {"source": "editions", "ref": "OL1M", "isbn_13": None}
    assert _guess() == 0  # still down: it goes on waiting
    assert _entry(user_id).wanted_edition_id == "OL1M"
    library.error = None
    assert _guess() == 1
    entry = _entry(user_id)
    assert (entry.edition.isbn_13, entry.edition_source) == ("9780141439518", EditionSource.picked)
    assert entry.wanted_edition_id is None


def test_an_edition_open_library_no_longer_has_is_guessed(alice, library):
    library.error = httpx.ConnectError("down")
    run_import(alice[0]["id"], archive(library=[_book()]))
    library.error = None
    del library.json["/books/OL1M.json"]
    assert _guess() == 1
    entry = _entry(alice[0]["id"])
    assert (entry.edition_id, entry.edition_source, entry.wanted_edition_id) == (None, EditionSource.guess, None)


def test_a_guessed_edition_does_not_wait(alice, library):
    library.error = httpx.ConnectError("down")
    run_import(alice[0]["id"], archive(library=[_book("guess")]))
    assert _entry(alice[0]["id"]).wanted_edition_id is None


def test_an_edition_stored_here_needs_no_open_library(alice, bob, library):
    run_import(alice[0]["id"], archive(library=[_book()]))
    library.error = httpx.ConnectError("down")
    run_import(bob[0]["id"], archive(library=[_book()]))
    entry = _entry(bob[0]["id"])
    assert (entry.edition.openlibrary_edition_id, entry.edition_source) == ("OL1M", EditionSource.isbn)


def test_choosing_no_edition_ends_the_wait(client, alice, library):
    library.error = httpx.ConnectError("down")
    run_import(alice[0]["id"], archive(library=[_book()]))
    entry_id = _entry(alice[0]["id"]).id
    client.patch(f"/media/{entry_id}", json={"edition_id": None}, headers=alice[1]).raise_for_status()
    assert _entry(alice[0]["id"]).wanted_edition_id is None
