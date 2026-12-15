#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 06:08:15.726845
Revised: 2026/12/15 01:03:39.500671

A reader's edition on the library (item 76, 85): the guess when a book is
added, an edition picked by its Renar ``edition_id`` or named by an ISBN on
POST and PATCH ``/media``, the pages total it brings, Open Library being down
(a guess skipped, a pick a 502), the daily guess, and editions across merges.
"""

import httpx
import pytest
from _book_helpers import book_title_id
from _edition_helpers import EDITIONS_PATH, SPANISH_NEW, open_library_editions, record, store_editions
from _openlibrary_helpers import WORK

from renar_backend import books_periodic
from renar_backend.catalog.editions import store_edition
from renar_backend.database import SessionLocal
from renar_backend.models import Edition, EditionSource, LibraryEntry, MediaType, Title, User
from renar_backend.openlibrary import openlibrary_api

pytestmark = pytest.mark.regression


@pytest.fixture
def library(fake_openlibrary):
    return open_library_editions(fake_openlibrary)


@pytest.fixture
def editions(client, alice, library) -> dict[str, int]:
    return store_editions(client, alice[1])


def _book(**fields) -> dict:
    """A book on the work's catalog title (its stub), with the body's fields."""
    return {"media_type": "book", "title": "Pride and Prejudice", "title_id": book_title_id(), **fields}


def _other_work_edition() -> int:
    """A stored edition of another work (OL1W): one this book can't take."""
    other = book_title_id("OL1W", title="Another book")
    with SessionLocal() as db:
        row = store_edition(db, db.get(Title, other), openlibrary_api.edition_of(record("OL9M", work="OL1W", pages=10)))
        db.commit()
        return row.id


def _add(client, headers, body: dict, *, expect: int = 201) -> dict:
    r = client.post("/media", json=body, headers=headers)
    assert r.status_code == expect, r.text
    return r.json()


def _patch(session: tuple, entry_id: int, body: dict, *, expect: int = 200) -> dict:
    client, headers = session
    r = client.patch(f"/media/{entry_id}", json=body, headers=headers)
    assert r.status_code == expect, r.text
    return r.json()


def test_a_new_book_gets_the_edition_guessed_in_the_app_language(client, alice, editions):
    entry = _add(client, alice[1], _book(language="es"))
    assert entry["edition"]["edition_id"] == editions["OL3M"] and entry["edition_source"] == "guess"
    assert entry["pages_total"] == 512


def test_without_a_language_the_account_language_guesses(client, alice, editions):
    entry = _add(client, alice[1], _book())
    assert entry["edition"]["edition_id"] == editions["OL1M"]


def test_a_book_added_with_an_isbn_keeps_that_edition(client, alice, library):
    entry = _add(client, alice[1], _book(isbn="0141439513", status="completed"))
    assert entry["edition"]["isbn_13"] == "9780141439518" and entry["edition_source"] == "isbn"
    assert entry["pages_read"] == 432  # finished: the edition's length is read


def test_a_book_added_with_a_picked_edition_keeps_it(client, alice, editions):
    entry = _add(client, alice[1], _book(edition_id=editions["OL1M"]))
    assert entry["edition_source"] == "picked"


def test_an_edition_of_another_work_adds_nothing(client, alice, library):
    other = _other_work_edition()
    r = client.post("/media", json=_book(edition_id=other), headers=alice[1])
    assert r.status_code == 422 and r.json()["detail"] == "That edition belongs to another book"
    r = client.post("/media", json=_book(isbn="9780804429573"), headers=alice[1])
    assert r.status_code == 404 and r.json()["detail"] == "No book with that ISBN"
    with SessionLocal() as db:
        assert db.query(LibraryEntry).count() == 0


def test_an_edition_and_an_isbn_together_are_422(client, alice, editions):
    _add(client, alice[1], _book(edition_id=editions["OL1M"], isbn="9780141439518"), expect=422)
    _add(client, alice[1], _book(isbn="9780141439519"), expect=422)
    _add(client, alice[1], {"media_type": "film", "title": "Heat", "isbn": "9780141439518"}, expect=422)


def test_an_edition_on_a_book_without_a_work_is_422(client, alice, editions):
    body = {"media_type": "book", "title": "Notes", "edition_id": editions["OL1M"]}
    _add(client, alice[1], body, expect=422)
    entry = _add(client, alice[1], {"media_type": "book", "title": "Notes"})
    assert entry["edition"] is None and entry["edition_source"] is None
    r = client.patch(f"/media/{entry['id']}", json={"edition_id": editions["OL1M"]}, headers=alice[1])
    assert r.status_code == 422 and r.json()["detail"] == "That edition belongs to another book"
    # Regression: clearing the edition was refused the same way, though there is nothing to belong to
    cleared = _patch((client, alice[1]), entry["id"], {"edition_id": None})
    assert cleared["edition"] is None


def test_picking_an_edition_changes_the_total_and_keeps_the_pages_read(client, alice, editions):
    entry = _add(client, alice[1], _book(language="es", pages_read=100))
    picked = _patch((client, alice[1]), entry["id"], {"edition_id": editions["OL1M"]})
    assert picked["pages_read"] == 100 and picked["pages_total"] == 432 and picked["edition_source"] == "picked"
    own = _patch((client, alice[1]), entry["id"], {"edition_pages": 450})
    assert own["pages_total"] == 450  # the reader's own count wins
    by_isbn = _patch((client, alice[1]), entry["id"], {"isbn": "978-0-14-143951-8"})
    assert by_isbn["edition_source"] == "isbn"
    cleared = _patch((client, alice[1]), entry["id"], {"edition_id": None})
    assert cleared["edition"] is None and cleared["edition_source"] is None


def test_patching_an_edition_of_another_work_is_422_and_keeps_the_old_one(client, alice, editions):
    entry = _add(client, alice[1], _book())
    r = client.patch(f"/media/{entry['id']}", json={"edition_id": _other_work_edition()}, headers=alice[1])
    assert r.status_code == 422
    kept = client.get(f"/media/{entry['id']}", headers=alice[1]).json()
    assert kept["edition"]["edition_id"] == editions["OL1M"]
    _patch((client, alice[1]), entry["id"], {"edition_id": 987654}, expect=404)


def test_two_readers_share_one_edition_row(client, alice, bob, library):
    _add(client, alice[1], _book(isbn="9780141439518"))
    _add(client, bob[1], _book())
    with SessionLocal() as db:
        assert db.query(Edition).count() == 1


def test_a_work_without_editions_is_guessed_once_as_none(client, alice, library):
    del library.json[EDITIONS_PATH]
    entry = _add(client, alice[1], _book())
    assert entry["edition"] is None and entry["edition_source"] is None
    with SessionLocal() as db:
        assert db.get(LibraryEntry, entry["id"]).edition_source == EditionSource.guess


# ---------- Open Library down, the daily task ----------


def test_open_library_down_adds_the_book_and_the_task_guesses_later(client, alice, library, caplog):
    library.error = httpx.ConnectError("down")
    entry = _add(client, alice[1], _book())
    assert entry["edition"] is None
    assert "no edition guessed yet" in caplog.text
    with SessionLocal() as db:
        assert books_periodic.guess_missing_editions(db) == 0  # still down: the run stops
    library.error = None
    with SessionLocal() as db:
        assert books_periodic.guess_missing_editions(db) == 1
        assert db.get(LibraryEntry, entry["id"]).edition.openlibrary_edition_id == "OL1M"
        assert books_periodic.guess_missing_editions(db) == 0  # done once


def test_a_picked_edition_while_open_library_is_down_is_502(client, alice, editions, library):
    entry = _add(client, alice[1], _book())
    library.error = httpx.ConnectError("down")
    r = client.patch(f"/media/{entry['id']}", json={"edition_id": editions["OL3M"]}, headers=alice[1])
    assert r.status_code == 502 and r.json()["detail"] == "The book catalog is unavailable"


# ---------- storage and merges ----------


def test_an_isbn_another_edition_holds_is_stored_without_it(client, alice, library):
    _add(client, alice[1], _book(isbn="9780141439518"))
    twin = openlibrary_api.edition_of(record("OL5M", pages=9, isbn="9780141439518"))
    with SessionLocal() as db:
        title = db.query(Title).filter(Title.openlibrary_work_id == WORK).one()
        row = store_edition(db, title, twin)
        db.commit()
        assert row.isbn_13 is None and row.page_count == 9
        again = store_edition(db, title, twin | {"page_count": 10})
        assert again.id == row.id and again.page_count == 10


@pytest.mark.parametrize("isbn", ["9780000000002", None], ids=["with-isbn", "without-isbn"])
def test_the_same_edition_stored_by_a_concurrent_request_keeps_its_isbn(client, alice, library, monkeypatch, isbn):
    """The insert loses to another request storing this very edition: its ISBN is
    not taken for another edition's, so the row keeps it. Without one, the other
    editions that have none are no clash."""
    from renar_backend.catalog import editions as editions_module

    _add(client, alice[1], _book())
    fields = {"pages": 7} | ({"isbn": isbn} if isbn else {})
    lone = openlibrary_api.edition_of(record("OL6M", **fields))
    original = editions_module._row_for

    def _raced(db, title, edition, *, known):
        row = original(db, title, edition, known=known)
        if row.id is None:  # the first attempt: the other request commits first
            with SessionLocal() as other:
                other.add_all(Edition(title_id=title.id, openlibrary_edition_id=key) for key in ("OL7M", "OL8M"))
                other.add(Edition(title_id=title.id, openlibrary_edition_id="OL6M", isbn_13=isbn))
                other.commit()
        return row

    monkeypatch.setattr(editions_module, "_row_for", _raced)
    with SessionLocal() as db:
        title = db.query(Title).filter(Title.openlibrary_work_id == WORK).one()
        row = store_edition(db, title, lone)
        db.commit()
        assert (row.isbn_13, row.page_count) == (isbn, 7)


def test_a_merged_book_keeps_its_readers_editions(client, alice, library):
    from renar_backend.catalog.title_merge import merge_titles

    entry = _add(client, alice[1], _book())
    with SessionLocal() as db:
        book = db.query(Title).filter(Title.openlibrary_work_id == WORK).one()
        twin = Title(media_type=MediaType.book, title="Pride and Prejudice", title_key="pride and prejudice")
        db.add(twin)
        db.flush()
        merge_titles(db, loser=book, winner=twin)
        db.commit()
        assert [e.title_id for e in db.query(Edition)] == [twin.id]
        assert db.get(LibraryEntry, entry["id"]).edition.openlibrary_edition_id == "OL1M"


def test_a_cleared_edition_stays_cleared_by_the_daily_guess(client, alice, library):
    entry = _add(client, alice[1], _book())
    _patch((client, alice[1]), entry["id"], {"edition_id": None})
    with SessionLocal() as db:
        assert books_periodic.guess_missing_editions(db) == 0
        assert db.get(LibraryEntry, entry["id"]).edition_id is None


def test_an_edition_and_an_isbn_together_on_patch_are_422(client, alice, editions):
    entry = _add(client, alice[1], _book())
    _patch((client, alice[1]), entry["id"], {"edition_id": editions["OL1M"], "isbn": "9780141439518"}, expect=422)


def test_an_edition_record_without_a_good_key_is_no_edition(client, alice, library):
    library.json["/isbn/9780804429573.json"] = {"works": [{"key": f"/works/{WORK}"}]}
    entry = _add(client, alice[1], _book())
    _patch((client, alice[1]), entry["id"], {"isbn": "9780804429573"}, expect=404)
    r = client.get("/catalog/isbn/9780804429573", headers=alice[1])
    assert r.status_code == 404 and r.json()["detail"] == "No book with that ISBN"
    assert openlibrary_api.edition_of({"key": 5}) is None


def test_a_galician_reader_gets_an_english_edition_and_without_one_none(client, alice, bob, library, editions):
    entry = _add(client, alice[1], _book(language="gl"))
    assert entry["edition"]["edition_id"] == editions["OL1M"] and entry["edition_source"] == "guess"
    library.json[EDITIONS_PATH] = {"entries": [SPANISH_NEW, record("OL7M", pages=300, year=2024, lang="rum")]}
    openlibrary_api._editions_cache.clear()
    other = _add(client, bob[1], _book(language="eo"))
    assert other["edition"] is None and other["pages_total"] == 351  # the title's count applies


def test_the_daily_guess_falls_back_to_english_too(client, alice, library):
    library.error = httpx.ConnectError("down")
    with SessionLocal() as db:
        db.get(User, alice[0]["id"]).language = "gl"
        db.commit()
    entry = _add(client, alice[1], _book())
    library.error = None
    with SessionLocal() as db:
        assert books_periodic.guess_missing_editions(db) == 1
        assert db.get(LibraryEntry, entry["id"]).edition.language == "eng"
