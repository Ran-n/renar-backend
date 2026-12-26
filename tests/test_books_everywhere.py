#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 05:51:35.335771
Revised: 2026/12/26 18:39:45.675795

Books wherever a title shows up (items 74, 85): stats count books read, books
being read and pages read without adding watch time; a finished book is an
activity day and a diary entry; the TMDB background jobs and /upcoming never
look a book up; keys, the by-title lookup, ratings, lists, comments and the
feed name a book by its Renar title id, and a rating query naming neither a
title nor a media type is a 422.
"""

import pytest
from _book_helpers import book_title_id

from renar_backend.database import SessionLocal
from renar_backend.models import Title, User
from renar_backend.social.notifier import (
    Fetchers,
    Matchers,
    check_new_episodes,
    check_upcoming_films,
    resync_tmdb_metadata,
    retry_unmatched_titles,
)
from renar_backend.tmdb.title_facts import _country_codes
from renar_backend.tmdb.title_people import sync_title_people
from renar_backend.tmdb.tmdb_store import sync_title_details

pytestmark = pytest.mark.regression


def _add(client, headers, **body) -> dict:
    r = client.post("/media", json=body, headers=headers)
    assert r.status_code == 201, r.text
    return r.json()


def _patch(client, headers, entry_id: int, **body) -> dict:
    r = client.patch(f"/media/{entry_id}", json=body, headers=headers)
    assert r.status_code == 200, r.text
    return r.json()


def _book(client, headers, work: str, *, page_count: int | None = None, **fields) -> dict:
    """A book of the catalog (its stub, filled with ``page_count`` as a details answer would)."""
    title_id = book_title_id(work, title=f"Book {work}", page_count=page_count)
    return _add(client, headers, media_type="book", title=f"Book {work}", title_id=title_id, **fields)


def _library(client, headers) -> tuple[dict, dict]:
    """One finished film, one show three episodes in, a finished book read
    twice and a book at page 120; returns the two books."""
    _add(client, headers, media_type="film", title="Film", runtime_minutes=100, status="completed")
    show = _add(client, headers, media_type="tv_show", title="Show", runtime_minutes=30, status="watching")
    _patch(client, headers, show["id"], episodes_watched=3)
    done = _book(client, headers, "OL1W", page_count=300, status="watching")
    _patch(client, headers, done["id"], status="completed")
    assert client.post(f"/media/{done['id']}/rewatch", json={}, headers=headers).status_code == 200
    reading = _book(client, headers, "OL2W", page_count=500, pages_read=120)
    return done, reading


def test_stats_count_books_and_their_pages_but_no_watch_time(client, alice):
    _library(client, alice[1])
    stats = client.get("/stats", headers=alice[1]).json()
    assert (stats["books_read"], stats["books_reading"], stats["pages_read"]) == (2, 1, 300 + 300 + 120)
    assert (stats["film_minutes"], stats["tv_minutes"], stats["total_watch_minutes"]) == (100, 90, 190)
    assert (stats["films_watched"], stats["episodes_watched"]) == (1, 3)
    assert stats["by_type"] == {"film": 1, "tv_show": 1, "book": 2}
    with SessionLocal() as db:
        assert db.get(User, alice[0]["id"]).total_watch_minutes == 190


def test_a_book_finish_is_an_activity_day(client, alice):
    book = _book(client, alice[1], "OL3W")
    assert client.get("/stats", headers=alice[1]).json()["current_streak_days"] == 0
    _patch(client, alice[1], book["id"], status="watching")
    assert client.get("/stats", headers=alice[1]).json()["current_streak_days"] == 0  # a start is no finish
    _patch(client, alice[1], book["id"], status="completed")
    stats = client.get("/stats", headers=alice[1]).json()
    assert stats["current_streak_days"] == 1 and stats["episodes_last_7_days"] == 0


def test_a_film_finish_is_a_streak_day_too(client, alice):
    r = client.post("/media", json={"media_type": "film", "title": "Heat", "status": "watching"}, headers=alice[1])
    assert r.status_code == 201, r.text
    assert client.get("/stats", headers=alice[1]).json()["current_streak_days"] == 0  # a start is no finish
    _patch(client, alice[1], r.json()["id"], status="completed")
    stats = client.get("/stats", headers=alice[1]).json()
    assert stats["current_streak_days"] == 1 and stats["longest_streak_days"] == 1


def test_a_finished_book_is_in_the_diary(client, alice):
    book = _book(client, alice[1], "OL4W", status="completed")
    _add(client, alice[1], media_type="film", title="Film", status="completed")
    diary = client.get("/diary", headers=alice[1]).json()
    assert sorted(e["type"] for e in diary) == ["book", "film"]
    books = client.get("/diary", params={"type": "book"}, headers=alice[1]).json()
    assert [(e["item_id"], e["media_type"]) for e in books] == [(book["id"], "book")]


def test_a_book_being_read_is_up_next(client, alice):
    book = _book(client, alice[1], "OL5W", pages_read=10)
    params = {"status_filter": "watching", "order_by": "last_watched"}
    assert [e["id"] for e in client.get("/media", params=params, headers=alice[1]).json()] == [book["id"]]


def _never(*args, **kwargs):
    raise AssertionError("TMDB was called for a book")


def test_the_tmdb_jobs_never_look_a_book_up(client, alice):
    _book(client, alice[1], "OL6W", status="watching")
    _add(client, alice[1], media_type="book", title="A manual book")
    with SessionLocal() as db:
        assert resync_tmdb_metadata(db, fetch_show=_never, fetch_film=_never, pace_seconds=0) == 0
        matchers = Matchers(search_tv=_never, search_movie=_never, find_by_tvdb=_never)
        assert retry_unmatched_titles(db, matchers, Fetchers(_never, _never), pace_seconds=0) == 0
        assert check_new_episodes(db, fetch=_never) == 0
        assert check_upcoming_films(db, fetch=_never) == 0
    assert client.get("/upcoming", headers=alice[1]).json() == []
    assert client.get("/upcoming", params={"media_type": "book"}, headers=alice[1]).json() == []
    assert client.get("/upcoming/history", params={"media_type": "book"}, headers=alice[1]).json() == []


def test_the_tmdb_writers_refuse_a_book(client, alice):
    _book(client, alice[1], "OL7W")
    with SessionLocal() as db:
        book = db.query(Title).one()
        for call in (
            lambda: sync_title_details(db, book, {}),
            lambda: sync_title_people(db, book, {}, credits=None),
            lambda: _country_codes(book.media_type, {}),
        ):
            with pytest.raises(ValueError, match="book"):
                call()
        with pytest.raises(ValueError, match="book"):
            Matchers(search_tv=_never, search_movie=_never).match(book)


def test_keys_and_the_by_title_lookup_name_a_book_by_its_title_id(client, alice):
    book = _book(client, alice[1], "OL8W")
    keys = client.get("/media/keys", headers=alice[1]).json()
    names = {"media_type": "book", "title_id": book["title_id"], "title": "Book OL8W", "url": None}
    assert [{field: key[field] for field in names} for key in keys] == [names]
    found = client.get(f"/media/by-title/{book['title_id']}", headers=alice[1])
    assert found.status_code == 200 and found.json()["id"] == book["id"]
    missing = client.get(f"/media/by-title/{book_title_id('OL9W')}", headers=alice[1])
    assert missing.status_code == 404
    assert client.get("/media/by-title/0", headers=alice[1]).status_code == 422


def test_ratings_of_a_book_by_its_title_id(client, alice, bob):
    alices = _book(client, alice[1], "OL10W", status="completed", rating=80)
    _book(client, bob[1], "OL10W", status="completed", rating=60)
    title_id = alices["title_id"]
    one = client.get("/media/ratings", params={"title_id": title_id}, headers=alice[1])
    assert one.json() == {"average": 70, "count": 2}
    batch = client.post(
        "/media/ratings/batch",
        json={"title_ids": [title_id, book_title_id("OL11W")]},
        headers=alice[1],
    )
    assert batch.json() == {str(title_id): {"average": 70, "count": 2}}


@pytest.mark.parametrize(
    "body",
    [
        {},
        {"title_ids": []},
        {"title_ids": [0]},
        {"title_ids": list(range(1, 102))},
        {"tmdb_ids": [1]},
        {"openlibrary_work_ids": ["OL1W"]},
    ],
)
def test_a_ratings_batch_that_names_no_title_ids_is_422(client, alice, body):
    assert client.post("/media/ratings/batch", json=body, headers=alice[1]).status_code == 422


@pytest.mark.parametrize(
    ("params", "detail"),
    [
        ({"media_type": "book"}, "Provide title_id, or media_type and title"),
    ],
)
def test_a_rating_query_that_names_no_title_is_422(client, alice, params, detail):
    r = client.get("/media/ratings", params=params, headers=alice[1])
    assert r.status_code == 422 and r.json()["detail"] == detail


def test_a_book_cannot_name_a_film_title_id(client, alice):
    film = _add(client, alice[1], media_type="film", title="Heat")
    body = {"media_type": "book", "title_id": film["title_id"], "title": "Heat"}
    r = client.post("/media", json=body, headers=alice[1])
    assert r.status_code == 422 and r.json()["detail"] == "That title is of another media type"


def test_a_list_holds_a_book_by_its_title_id(client, alice):
    lst = client.post("/lists", json={"name": "Reading"}, headers=alice[1]).json()
    url = f"/lists/{lst['id']}/items"
    title_id = book_title_id("OL12W", title="Emma")
    added = client.post(url, json={"media_type": "book", "title_id": title_id}, headers=alice[1])
    assert added.status_code == 201 and added.json()["title_id"] == title_id
    again = client.post(url, json={"media_type": "book", "title_id": title_id}, headers=alice[1])
    assert again.status_code == 409
    unknown = client.post(url, json={"media_type": "book", "title_id": 987654}, headers=alice[1])
    assert unknown.status_code == 404
    detail = client.get(f"/lists/{lst['id']}", headers=alice[1]).json()
    assert [i["title_id"] for i in detail["items"]] == [title_id]


def test_a_comment_on_a_book_finds_the_readers_title(client, alice):
    title_id = _book(client, alice[1], "OL13W")["title_id"]
    body = {"media_type": "book", "title_id": title_id, "text": "Lovely"}
    assert client.post("/comments", json=body, headers=alice[1]).status_code == 201
    thread = client.get("/comments", params={"media_type": "book", "title_id": title_id}, headers=alice[1]).json()
    assert [c["text"] for c in thread] == ["Lovely"]
    with SessionLocal() as db:
        assert db.query(Title).count() == 1


def test_the_feed_shows_a_books_pages(client, alice, bob):
    (bob_user, bob_headers) = bob
    assert client.post(f"/users/{bob_user['id']}/follow", headers=alice[1]).status_code == 204
    book = _book(client, bob_headers, "OL14W", page_count=400, edition_pages=420, pages_read=40)
    (entry,) = client.get("/feed", headers=alice[1]).json()
    assert (entry["media_type"], entry["title_id"], entry["pages_read"], entry["page_count"]) == (
        "book",
        book["title_id"],
        40,
        420,
    )
    assert entry["episodes_watched"] == 0


def test_a_comment_first_then_the_first_reader_fills_the_book_from_open_library(client, alice, fake_openlibrary):
    fake_openlibrary.record_work()
    title_id = book_title_id(title="P&P")
    body = {"media_type": "book", "title_id": title_id, "text": "First"}
    assert client.post("/comments", json=body, headers=alice[1]).status_code == 201
    entry = _add(client, alice[1], media_type="book", title="P&P", title_id=title_id)
    assert (entry["page_count"], [a["name"] for a in entry["authors"]]) == (351, ["Jane Austen"])
    assert entry["title"] == "Pride and Prejudice"  # Open Library's, not the first one somebody gave it
