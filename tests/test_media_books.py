#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 05:32:27.260094
Revised: 2026/12/10 19:58:43.744154

Books in the library (items 72, 85): adding one by its catalog title id (its
facts come from Open Library) or by its name alone (its facts from the body),
one shared Title and one set of authors per book, pages read and the page
total of the reader's copy, the status a book's progress implies, and the 422
for a field that belongs to another media type.
"""

import pytest
from _book_helpers import book_title_id

from renar_backend.database import SessionLocal
from renar_backend.image_urls import title_image_url
from renar_backend.models import Author, LibraryEntry, MediaType, Title, WatchEvent
from renar_backend.schemas import MAX_PAGES_READ

pytestmark = pytest.mark.regression

_AUSTEN = {"name": "Jane Austen"}


def _book(**fields) -> dict:
    """A book the catalog has seen (its title id), with the body's fields."""
    return {"media_type": "book", "title": "Pride and Prejudice", "title_id": book_title_id(), **fields}


def _named(**fields) -> dict:
    """A book the catalog doesn't know: named by its text alone, its facts from the body."""
    return {"media_type": "book", "title": "Pride and Prejudice", **fields}


def _add(client, headers, body: dict, *, expect: int = 201) -> dict:
    r = client.post("/media", json=body, headers=headers)
    assert r.status_code == expect, r.text
    return r.json()


def _patch(session: tuple, entry_id: int, body: dict, *, expect: int = 200) -> dict:
    client, headers = session
    r = client.patch(f"/media/{entry_id}", json=body, headers=headers)
    assert r.status_code == expect, r.text
    return r.json()


def test_a_book_is_added_with_its_authors_in_order_and_its_page_count(client, alice):
    _, headers = alice
    entry = _add(client, headers, _named(page_count=432, authors=[_AUSTEN, {"name": "Second  Author"}], year=1813))
    assert entry["media_type"] == "book" and isinstance(entry["title_id"], int)
    assert entry["page_count"] == 432
    assert [a["name"] for a in entry["authors"]] == ["Jane Austen", "Second Author"]
    assert entry["pages_read"] == 0 and entry["pages_total"] == 432 and entry["progress_percent"] == 0
    again = client.get(f"/media/{entry['id']}", headers=headers).json()
    assert again["authors"] == entry["authors"]
    listed = client.get("/media", params={"media_type": "book"}, headers=headers).json()
    assert [e["id"] for e in listed] == [entry["id"]]


def test_the_same_book_twice_is_the_existing_duplicate_answer(client, alice):
    _, headers = alice
    _add(client, headers, _book())
    r = client.post("/media", json=_book(title="Another name"), headers=headers)
    assert r.status_code == 409 and r.json()["detail"] == "You already saved this title"


def test_two_readers_share_one_title_and_one_author_row(client, alice, bob, fake_openlibrary):
    fake_openlibrary.record_work()
    _add(client, alice[1], _book())
    _add(client, bob[1], _book())
    with SessionLocal() as db:
        assert db.query(Title).filter(Title.media_type == MediaType.book).count() == 1
        assert db.query(Author).count() == 1


def test_two_books_with_one_name_stay_two_books(client, alice):
    _, headers = alice
    _add(client, headers, _book())
    _add(client, headers, _book(title_id=book_title_id("OL15165350W")))
    with SessionLocal() as db:
        assert db.query(Title).filter(Title.media_type == MediaType.book).count() == 2


def test_a_hand_typed_author_is_the_same_author_by_the_same_name(client, alice, bob):
    _add(client, alice[1], {"media_type": "book", "title": "Zine", "authors": [{"name": " Ana  Pérez "}]})
    _add(client, bob[1], {"media_type": "book", "title": "Zine 2", "authors": [{"name": "Ana Pérez"}]})
    with SessionLocal() as db:
        assert [a.name for a in db.query(Author)] == ["Ana Pérez"]


@pytest.mark.parametrize("title_id", [0, -1, "OL66554W"])
def test_a_malformed_title_id_is_422(client, alice, title_id):
    _add(client, alice[1], _named(title_id=title_id), expect=422)


@pytest.mark.parametrize(
    ("media_type", "field", "value"),
    [
        ("film", "pages_read", 3),
        ("tv_show", "pages_read", 3),
        ("film", "edition_pages", 300),
        ("film", "isbn", "9780141439518"),
        ("tv_show", "page_count", 100),
        ("book", "episodes_watched", 2),
        ("book", "current_season", 1),
        ("book", "current_episode", 1),
    ],
)
def test_a_field_of_another_type_on_create_is_422(client, alice, media_type, field, value):
    body = {"media_type": media_type, "title": "X", field: value}
    r = client.post("/media", json=body, headers=alice[1])
    assert r.status_code == 422
    assert r.json()["detail"].startswith(field)


@pytest.mark.parametrize(
    ("media_type", "fields"),
    [
        ("film", {"pages_read": 1}),
        ("tv_show", {"pages_read": 1}),
        ("tv_show", {"edition_pages": 100}),
        ("book", {"episodes_watched": 1}),
        ("book", {"current_season": 1}),
        ("book", {"current_episode": 1}),
    ],
)
def test_a_field_of_another_type_on_update_is_422(client, alice, media_type, fields):
    entry = _add(client, alice[1], {"media_type": media_type, "title": "X"})
    word = {"film": "film", "tv_show": "TV show", "book": "book"}[media_type]
    body = _patch((client, alice[1]), entry["id"], fields, expect=422)
    assert body["detail"] == f"{next(iter(fields))} not applicable to a {word}"


@pytest.mark.parametrize("value", [None, -1, MAX_PAGES_READ + 1])
def test_a_bad_pages_read_is_422(client, alice, value):
    entry = _add(client, alice[1], _book())
    _patch((client, alice[1]), entry["id"], {"pages_read": value}, expect=422)


@pytest.mark.parametrize("value", [0, -5])
def test_a_bad_edition_pages_is_422(client, alice, value):
    entry = _add(client, alice[1], _book())
    _patch((client, alice[1]), entry["id"], {"edition_pages": value}, expect=422)
    _add(client, alice[1], _book(title_id=book_title_id("OL2W"), edition_pages=value), expect=422)


def test_pages_past_the_total_are_kept_and_change_no_status(client, alice):
    entry = _add(client, alice[1], _named(page_count=100, status="watching"))
    out = _patch((client, alice[1]), entry["id"], {"pages_read": 130})
    assert out["pages_read"] == 130 and out["status"] == "watching" and out["progress_percent"] == 100


def test_edition_pages_win_over_the_title_and_can_be_cleared(client, alice):
    entry = _add(client, alice[1], _named(page_count=480, edition_pages=500, status="watching"))
    out = _patch((client, alice[1]), entry["id"], {"pages_read": 50})
    assert (out["pages_total"], out["progress_percent"]) == (500, 10)
    out = _patch((client, alice[1]), entry["id"], {"edition_pages": None})
    assert (out["edition_pages"], out["pages_total"], out["progress_percent"]) == (None, 480, 10)


def test_no_total_leaves_the_progress_unknown(client, alice):
    entry = _add(client, alice[1], _named(pages_read=40))
    assert entry["pages_total"] is None and entry["progress_percent"] is None


def test_reading_a_page_of_a_planned_book_starts_it(client, alice):
    entry = _add(client, alice[1], _book())
    out = _patch((client, alice[1]), entry["id"], {"pages_read": 50})
    assert out["status"] == "watching" and out["last_watched_at"] is not None
    started = _add(client, alice[1], _book(title_id=book_title_id("OL3W"), pages_read=5))
    assert started["status"] == "watching"
    kept = _add(client, alice[1], _book(title_id=book_title_id("OL4W"), pages_read=5, status="want_to_watch"))
    assert kept["status"] == "want_to_watch"


def test_finishing_a_book_reads_its_known_length(client, alice):
    entry = _add(client, alice[1], _named(page_count=500, pages_read=120))
    out = _patch((client, alice[1]), entry["id"], {"status": "completed"})
    assert out["pages_read"] == 500 and out["progress_percent"] == 100
    added = _add(client, alice[1], _named(title="Second", page_count=300, status="completed"))
    assert added["pages_read"] == 300


def test_finishing_a_book_with_no_total_keeps_its_pages(client, alice):
    entry = _add(client, alice[1], _named(pages_read=120))
    out = _patch((client, alice[1]), entry["id"], {"status": "completed"})
    assert out["pages_read"] == 120


def test_a_finished_book_has_one_watch_event_and_a_reread_adds_one(client, alice):
    entry = _add(client, alice[1], _book())
    _patch((client, alice[1]), entry["id"], {"status": "watching"})
    _patch((client, alice[1]), entry["id"], {"status": "completed"})
    r = client.post(f"/media/{entry['id']}/rewatch", json={}, headers=alice[1])
    assert r.status_code == 200 and r.json()["rewatch_count"] == 1
    with SessionLocal() as db:
        events = db.query(WatchEvent).filter(WatchEvent.media_item_id == entry["id"]).all()
        assert len(events) == 2 and sum(bool(e.is_initial) for e in events) == 1


def test_a_book_has_no_episodes_or_seasons(client, alice):
    entry = _add(client, alice[1], _book())
    base = f"/media/{entry['id']}"
    assert client.put(f"{base}/episodes/1/1", json={}, headers=alice[1]).status_code == 422
    bulk = client.post(f"{base}/episodes/bulk", json={"season": 1, "episodes": [1]}, headers=alice[1])
    assert bulk.status_code == 422
    assert client.put(f"{base}/seasons/1/rating", json={"rating": 50}, headers=alice[1]).status_code == 422


def test_a_film_before_1880_is_422_but_an_old_book_is_fine(client, alice):
    _add(client, alice[1], {"media_type": "film", "title": "Old", "year": 1800}, expect=422)
    assert _add(client, alice[1], _named(year=-700))["year"] == -700


def test_a_rating_on_a_book_is_kept(client, alice):
    entry = _add(client, alice[1], _book(status="completed", rating=80))
    assert entry["rating"] == 80
    with SessionLocal() as db:
        assert db.get(LibraryEntry, entry["id"]).title_ref.rating_count == 1


def test_a_catalog_book_is_filled_from_open_library_not_the_body(client, alice, fake_openlibrary):
    fake_openlibrary.record_work()
    forged = _book(title="Forged", page_count=9, authors=[{"name": "Somebody Else"}], year=2001)
    entry = _add(client, alice[1], forged)
    assert (entry["title"], entry["page_count"], entry["year"]) == ("Pride and Prejudice", 351, 1813)
    assert [a["name"] for a in entry["authors"]] == ["Jane Austen"]
    assert entry["poster_url"] == title_image_url(entry["title_id"])
    assert entry["overview"].startswith("Pride and Prejudice is")
    assert entry["genres"] == sorted(["Love stories", "Sisters", "England -- Fiction"])
    calls = len(fake_openlibrary.calls)
    _add(client, alice[1], _book(), expect=409)
    assert len(fake_openlibrary.calls) == calls  # the Title is filled: no second fetch


def test_open_library_down_adds_the_catalog_book_and_says_so(client, alice, fake_openlibrary, caplog):
    fake_openlibrary.status = 503
    with caplog.at_level("WARNING", logger="renar_backend.catalog.book_titles"):
        entry = _add(client, alice[1], _book())
    assert entry["title"] == "Pride and Prejudice"
    assert any("Open Library unavailable while adding work" in r.getMessage() for r in caplog.records)


def test_an_unknown_work_cannot_be_added(client, alice, fake_openlibrary):
    _add(client, alice[1], _book(title_id=book_title_id("OL999W", title="Gone")), expect=404)
