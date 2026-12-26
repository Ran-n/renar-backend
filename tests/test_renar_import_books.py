#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 06:18:14.443482
Revised: 2026/12/26 00:42:09.710298

Books through a Renar export and re-import (item 83): a book comes back as
the same Open Library work with its authors, page count, pages read, own
page count and edition; two books with one name stay two; an entry already
in the library keeps the larger pages read; a malformed or unknown work id
falls back to the title text; out-of-range pages are dropped; an edition is
only restored through Open Library, and while it is down it is left for the
daily guess.
"""

import httpx
import pytest
from _book_helpers import book_title_id
from _openlibrary_helpers import WORK, WORK_JSON
from test_renar_import import _import_into, _library_7z

from renar_backend.database import SessionLocal
from renar_backend.models import Author, EditionSource, LibraryEntry, Title

pytestmark = pytest.mark.regression

_EMMA = "OL66562W"
_EDITION = {
    "key": "/books/OL1M",
    "works": [{"key": f"/works/{WORK}"}],
    "number_of_pages": 432,
    "isbn_13": ["9780141439518"],
}


def _row(**fields) -> dict:
    """A book row of the export (format 3): its ref is the work id, its authors and edition neutral too."""
    edition = fields.pop("edition", None)
    if "tmdb_id" in fields:
        fields["ref"] = str(fields.pop("tmdb_id"))
    if "openlibrary_work_id" in fields:
        fields["ref"] = fields.pop("openlibrary_work_id")
    row = {
        "source": "books",
        "ref": WORK,
        "title": "Pride and Prejudice",
        "status": "watching",
        "page_count": 351,
        "authors": [{"source": "authors", "ref": "OL21594A", "name": "Jane Austen"}, {"name": " "}, "nobody"],
        "pages_read": 120,
        "edition_pages": 400,
        **fields,
    }
    if edition is not None:
        row["edition"] = {
            "source": "editions",
            "ref": edition.get("openlibrary_edition_id"),
            "isbn_13": edition.get("isbn_13"),
        }
        row["edition_source"] = edition.get("source")
    return row


def _entries(user_id: int) -> list[LibraryEntry]:
    with SessionLocal() as db:
        entries = db.query(LibraryEntry).filter(LibraryEntry.user_id == user_id).order_by(LibraryEntry.id).all()
        for entry in entries:
            _ = entry.title_ref.authors, entry.edition
        return entries


@pytest.fixture
def library(fake_openlibrary):
    fake_openlibrary.record_work()  # its search doc is Pride and Prejudice's: Emma's details are its work's
    fake_openlibrary.json[f"/works/{_EMMA}.json"] = WORK_JSON | {"key": f"/works/{_EMMA}", "title": "Emma"}
    fake_openlibrary.json["/books/OL1M.json"] = _EDITION
    return fake_openlibrary


def test_an_exported_book_comes_back_whole(client, alice, fake_openlibrary):
    user, headers = alice
    fake_openlibrary.record_work()
    fake_openlibrary.json["/books/OL1M.json"] = _EDITION
    row = _row(edition={"openlibrary_edition_id": "OL1M", "isbn_13": "9780141439518", "source": "isbn"})
    summary = _import_into(client, _library_7z([row]), headers)
    assert summary["library_entries"] == 1
    (entry,) = _entries(user["id"])
    assert entry.title_ref.openlibrary_work_id == WORK
    assert [a.name for a in entry.title_ref.authors] == ["Jane Austen"]
    assert (entry.pages_read, entry.edition_pages) == (120, 400)
    assert entry.edition.openlibrary_edition_id == "OL1M" and entry.edition_source == EditionSource.isbn
    # storing the edition writes the entry early: it still doesn't count itself
    assert (entry.renar_trackers_at_add, entry.tmdb_votes_at_add) == (0, None)


def test_the_export_and_import_round_trip_keeps_a_book(client, alice, bob, fake_openlibrary):
    from test_renar_import import _download_export

    fake_openlibrary.record_work()
    fake_openlibrary.json["/books/OL1M.json"] = _EDITION
    fake_openlibrary.json[f"/works/{WORK}/editions.json"] = {"entries": [_EDITION]}
    title_id = book_title_id()
    edition_id = client.get(f"/catalog/{title_id}/editions", headers=alice[1]).json()[0]["edition_id"]
    body = {"media_type": "book", "title_id": title_id, "edition_id": edition_id, "pages_read": 50}
    assert client.post("/media", json=body, headers=alice[1]).status_code == 201
    archive = _download_export(client, alice[1])
    _import_into(client, archive, bob[1])
    (entry,) = _entries(bob[0]["id"])
    assert (entry.title_ref.openlibrary_work_id, entry.pages_read) == (WORK, 50)
    assert entry.edition.openlibrary_edition_id == "OL1M" and entry.edition_source == EditionSource.picked


def test_two_books_with_one_name_stay_two(client, alice, library):
    user, headers = alice
    rows = [_row(), _row(openlibrary_work_id=_EMMA)]
    assert _import_into(client, _library_7z(rows), headers)["library_entries"] == 2
    assert [e.title_ref.openlibrary_work_id for e in _entries(user["id"])] == [WORK, _EMMA]


def test_an_entry_already_there_keeps_the_larger_pages_read(client, alice, library):
    user, headers = alice
    body = {"media_type": "book", "title_id": book_title_id(), "pages_read": 200}
    assert client.post("/media", json=body, headers=headers).status_code == 201
    summary = _import_into(client, _library_7z([_row(pages_read=150)]), headers)
    # the entry's own page count was empty, so the file's fills it; the larger pages read stay
    assert summary["library_entries"] == 0 and summary["library_updated"] == 1
    assert _entries(user["id"])[0].pages_read == 200
    assert _entries(user["id"])[0].edition_pages == 400
    summary = _import_into(client, _library_7z([_row(pages_read=300)]), headers)
    assert summary["library_updated"] == 1
    assert _entries(user["id"])[0].pages_read == 300


@pytest.mark.parametrize("work_id", ["OL0W", "OL12A", 66554, "OL1W} UNION {"])
def test_a_malformed_work_id_falls_back_to_the_title(client, alice, library, work_id):
    user, headers = alice
    _import_into(client, _library_7z([_row(openlibrary_work_id=work_id)]), headers)
    (entry,) = _entries(user["id"])
    assert entry.title_ref.openlibrary_work_id is None and entry.title == "Pride and Prejudice"


def test_a_work_open_library_no_longer_has_falls_back_to_the_title(client, alice, library):
    user, headers = alice
    _import_into(client, _library_7z([_row(openlibrary_work_id="OL5W", title="Gone")]), headers)
    (entry,) = _entries(user["id"])
    assert entry.title_ref.openlibrary_work_id is None and entry.title == "Gone"
    assert [a.name for a in entry.title_ref.authors] == ["Jane Austen"]


@pytest.mark.parametrize("work_id", [None, "OL5W"])
def test_a_file_never_renames_a_known_author(client, alice, library, work_id):
    """By title alone, or by a work Open Library doesn't know: the file's author ids are not read."""
    user, headers = alice
    with SessionLocal() as db:
        db.add(Author(name="Jane Austen", openlibrary_author_id="OL21594A"))
        db.commit()
    planted = [{"source": "authors", "ref": "OL21594A", "name": "Somebody Else"}]
    _import_into(client, _library_7z([_row(openlibrary_work_id=work_id, title="Mine", authors=planted)]), headers)
    with SessionLocal() as db:
        assert db.query(Author).filter_by(openlibrary_author_id="OL21594A").one().name == "Jane Austen"
    (entry,) = _entries(user["id"])
    assert [(a.name, a.openlibrary_author_id) for a in entry.title_ref.authors] == [("Somebody Else", None)]


def test_out_of_range_pages_are_dropped(client, alice, library):
    user, headers = alice
    row = _row(pages_read=-1, edition_pages=0, page_count="many", openlibrary_work_id=_EMMA)
    _import_into(client, _library_7z([row]), headers)
    (entry,) = _entries(user["id"])
    assert (entry.pages_read, entry.edition_pages) == (0, None)


def test_a_book_never_takes_a_tmdb_id(client, alice, library):
    user, headers = alice
    _import_into(client, _library_7z([_row(tmdb_id=603)]), headers)
    with SessionLocal() as db:
        assert db.query(Title).filter(Title.tmdb_id.is_not(None)).count() == 0


def test_an_edition_of_another_work_or_none_is_left_for_the_guess(client, alice, library):
    user, headers = alice
    library.json["/books/OL2M.json"] = _EDITION | {"key": "/books/OL2M", "works": [{"key": "/works/OL1W"}]}
    rows = [
        _row(edition={"openlibrary_edition_id": "OL2M", "source": "picked"}),
        _row(openlibrary_work_id=_EMMA, edition={"openlibrary_edition_id": "OL3M", "source": "nonsense"}),
    ]
    _import_into(client, _library_7z(rows), headers)
    assert [(e.edition_id, e.edition_source) for e in _entries(user["id"])] == [(None, None), (None, None)]


def test_an_unknown_source_is_picked(client, alice, library):
    user, headers = alice
    _import_into(client, _library_7z([_row(edition={"openlibrary_edition_id": "OL1M", "source": 7})]), headers)
    assert _entries(user["id"])[0].edition_source == EditionSource.picked


def test_open_library_down_leaves_editions_for_the_guess_and_asks_once(client, alice, library):
    user, headers = alice
    _import_into(client, _library_7z([_row(), _row(openlibrary_work_id=_EMMA)]), headers)  # titles first
    with SessionLocal() as db:
        db.query(LibraryEntry).delete()
        db.commit()
    library.error = httpx.ConnectError("down")
    calls = len(library.calls)
    edition = {"openlibrary_edition_id": "OL1M"}
    rows = [_row(edition=edition), _row(openlibrary_work_id=_EMMA, edition=edition)]
    _import_into(client, _library_7z(rows), headers)
    assert [e.edition_id for e in _entries(user["id"])] == [None, None]
    edition_calls = [p for p in library.paths()[calls:] if p.startswith("/books/")]
    assert len(set(edition_calls)) == 1  # the first failure stops the rest (its retries ask the same path)


def test_a_work_open_library_merged_re_imports_onto_the_same_entry(client, alice, library):
    user, headers = alice
    library.json["/works/OL9W.json"] = {"type": {"key": "/type/redirect"}, "location": f"/works/{WORK}"}
    archive = _library_7z([_row(openlibrary_work_id="OL9W", pages_read=10)])
    assert _import_into(client, archive, headers)["library_entries"] == 1
    summary = _import_into(client, _library_7z([_row(openlibrary_work_id="OL9W", pages_read=20)]), headers)
    assert summary["library_entries"] == 0 and summary["library_updated"] == 1
    (entry,) = _entries(user["id"])
    assert (entry.title_ref.openlibrary_work_id, entry.pages_read) == (WORK, 20)


def test_open_library_down_keeps_only_the_name_of_a_work_nobody_has(client, alice, fake_openlibrary):
    """The file's year, page count and authors never reach the shared Title:
    filling it later only fills empty fields, so they would stay for good."""
    user, headers = alice
    fake_openlibrary.error = httpx.ConnectError("down")
    _import_into(client, _library_7z([_row(year=1999, page_count=9)]), headers)
    title = _entries(user["id"])[0].title_ref
    assert (title.openlibrary_work_id, title.title) == (WORK, "Pride and Prejudice")
    assert (title.year, title.page_count, title.authors) == (None, None, [])
