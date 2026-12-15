#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 20:38:09.241458
Revised: 2026/12/10 22:01:37.002681

The catalog's title routes (item 85): ``GET /catalog/{title_id}`` for a film,
a series and a book, a merged title's old id answering as its survivor, the
ISBN lookup, and a book's editions, which are stored so each has a Renar
``edition_id``. A title with no catalog entry is a 404 for these routes.
"""

import pytest
from _catalog_helpers import FILM, seed_title
from _openlibrary_helpers import WORK

from renar_backend.catalog.title_merge import merge_titles
from renar_backend.database import SessionLocal
from renar_backend.models import MediaType, Title

pytestmark = pytest.mark.regression

ISBN = "9780141439518"
EDITION = {
    "key": "/books/OL7353617M",
    "title": "Pride and Prejudice",
    "isbn_13": [ISBN],
    "number_of_pages": 279,
    "publishers": ["Penguin Classics"],
    "publish_date": "March 2003",
    "languages": [{"key": "/languages/eng"}],
    "covers": [8231856],
    "works": [{"key": f"/works/{WORK}"}],
}


def _title(db, media_type, **fields) -> int:
    return seed_title(db, media_type, **fields)


def test_a_film_details_name_its_title_id_and_the_films_facts(client, alice, fake_tmdb):
    fake_tmdb.record_film()
    with SessionLocal() as db:
        title_id = _title(db, MediaType.film, tmdb_id=603, title="The Matrix")
    r = client.get(f"/catalog/{title_id}", headers=alice[1])
    assert r.status_code == 200, r.text
    body = r.json()
    assert (body["id"], body["type"], body["title"], body["year"]) == (title_id, "film", "The Matrix", 1999)
    assert (body["runtime_minutes"], body["genres"], body["vote_average"]) == (136, ["Science Fiction"], 82)
    assert body["poster_url"] == f"/images/titles/{title_id}/poster?size=w342"
    assert body["backdrop_url"] == f"/images/titles/{title_id}/backdrop?size=w780"
    assert body["seasons"] is None and body["release_date"] == "1999-03-31"
    assert "603" not in r.text and "tmdb" not in r.text


def test_a_series_details_list_its_seasons_without_specials(client, alice, fake_tmdb):
    fake_tmdb.record_show()
    with SessionLocal() as db:
        title_id = _title(db, MediaType.tv_show, tmdb_id=1399, title="Game of Thrones")
    body = client.get(f"/catalog/{title_id}", headers=alice[1]).json()
    assert body["type"] == "series" and body["total_seasons"] == 8
    assert [s["season"] for s in body["seasons"]] == [1]
    assert body["show_status"] == "Ended" and body["last_air_year"] == 2019


def test_a_details_call_marks_the_title_seen(client, alice, fake_tmdb):
    fake_tmdb.record_film()
    with SessionLocal() as db:
        title_id = _title(db, MediaType.film, tmdb_id=603, title="The Matrix")
        before = db.get(Title, title_id).last_seen_at
    client.get(f"/catalog/{title_id}", headers=alice[1])
    with SessionLocal() as db:
        assert db.get(Title, title_id).last_seen_at is not None
        assert before is None


def test_a_merged_titles_old_id_answers_as_its_survivor(client, alice, fake_tmdb):
    fake_tmdb.record_film()
    fake_tmdb.record_film(604, FILM | {"id": 604, "title": "The Matrix Reloaded"})
    with SessionLocal() as db:
        loser = db.get(Title, _title(db, MediaType.film, tmdb_id=603, title="The Matrix"))
        winner = db.get(Title, _title(db, MediaType.film, tmdb_id=604, title="The Matrix Reloaded"))
        loser_id, winner_id = loser.id, winner.id
        merge_titles(db, loser=loser, winner=winner)
        db.commit()
    r = client.get(f"/catalog/{loser_id}", headers=alice[1])
    assert r.status_code == 200, r.text
    assert r.json()["id"] == winner_id


def test_an_id_never_issued_is_404(client, alice):
    assert client.get("/catalog/999999", headers=alice[1]).status_code == 404


def test_a_title_with_no_catalog_entry_is_404(client, alice):
    with SessionLocal() as db:
        title_id = _title(db, MediaType.film, title="Made Up Film")
    r = client.get(f"/catalog/{title_id}", headers=alice[1])
    assert (r.status_code, r.json()["detail"]) == (404, "Not found")


def test_a_film_the_catalog_no_longer_knows_is_404(client, alice, fake_tmdb):
    with SessionLocal() as db:
        title_id = _title(db, MediaType.film, tmdb_id=777, title="Gone")
    assert client.get(f"/catalog/{title_id}", headers=alice[1]).status_code == 404


def test_a_book_details_name_its_authors_and_overview(client, alice, fake_openlibrary):
    fake_openlibrary.record_work()
    with SessionLocal() as db:
        title_id = _title(db, MediaType.book, openlibrary_work_id=WORK, title="Pride and Prejudice")
    r = client.get(f"/catalog/{title_id}", headers=alice[1])
    assert r.status_code == 200, r.text
    body = r.json()
    assert (body["id"], body["type"], body["title"], body["year"]) == (title_id, "book", "Pride and Prejudice", 1813)
    assert body["authors"] == [{"name": "Jane Austen"}]
    assert body["overview"].startswith("Pride and Prejudice is an 1813 novel")
    assert body["genres"] == ["Love stories", "Sisters", "England -- Fiction"]
    assert WORK not in r.text


def test_a_book_whose_work_is_gone_is_404(client, alice, fake_openlibrary):
    with SessionLocal() as db:
        title_id = _title(db, MediaType.book, openlibrary_work_id="OL1W", title="Gone")
    assert client.get(f"/catalog/{title_id}", headers=alice[1]).status_code == 404


def test_open_library_down_is_502_naming_the_book_catalog(client, alice, fake_openlibrary):
    from renar_backend.openlibrary.openlibrary_http import OpenLibraryUnavailable

    with SessionLocal() as db:
        title_id = _title(db, MediaType.book, openlibrary_work_id=WORK, title="Pride and Prejudice")
    fake_openlibrary.error = OpenLibraryUnavailable("down")
    r = client.get(f"/catalog/{title_id}", headers=alice[1])
    assert (r.status_code, r.json()["detail"]) == (502, "The book catalog is unavailable")
