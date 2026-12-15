#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 21:45:44.417842
Revised: 2026/12/15 02:32:11.858408

Catalog corners the feature files don't reach: an Open Library edition that
doesn't exist, a search result with no name, a still whose file name TMDB
doesn't serve, a credit with no person id, a book whose work has no name, and
a TMDB payload for a title Renar doesn't hold."""

import pytest
from _catalog_helpers import FILM, catalog_title_id, seed_title
from _openlibrary_helpers import SEARCH_DOC, WORK
from sqlalchemy import select

from renar_backend.database import SessionLocal
from renar_backend.models import MediaType, Title, User
from renar_backend.openlibrary import openlibrary_api
from renar_backend.openlibrary.openlibrary_http import OpenLibraryNotFound
from renar_backend.routers import catalog_books
from renar_backend.routers._catalog_answers import details_answer
from renar_backend.tmdb.tmdb_store import TmdbFetch, cached_tmdb

pytestmark = pytest.mark.regression


def test_an_open_library_edition_that_does_not_exist_is_not_found(fake_openlibrary):
    fake_openlibrary.json["/books/OL404M.json"] = {}
    with pytest.raises(OpenLibraryNotFound):
        openlibrary_api.edition("OL404M")


def test_a_search_result_with_no_name_is_left_out(client, alice, fake_tmdb):
    fake_tmdb.json["/search/movie"] = {
        "results": [
            {"id": 1, "title": "", "release_date": "2000-01-01"},
            {"id": 2, "title": "   ", "release_date": "2001-01-01"},
            {"id": 603, "title": "The Matrix"},
        ]
    }
    r = client.get("/catalog/search", params={"q": "matrix", "type": "film"}, headers=alice[1])
    assert r.status_code == 200, r.text
    assert [row["title"] for row in r.json()] == ["The Matrix"]


def test_a_still_named_by_an_unserved_file_is_not_found(client, alice, fake_tmdb):
    with SessionLocal() as db:
        title_id = seed_title(db, MediaType.tv_show, tmdb_id=1399, title="Game of Thrones")
    fake_tmdb.json["/tv/1399/season/1"] = {"episodes": [{"episode_number": 1, "still_path": "/odd.gif"}]}
    r = client.get(f"/images/titles/{title_id}/seasons/1/episodes/1/still", headers=alice[1])
    assert r.status_code == 404
    assert fake_tmdb.image_calls == []


@pytest.mark.parametrize(
    "payload",
    [{"episodes": None}, {"episodes": ["not a record"]}, {"episodes": [{"episode_number": 1, "still_path": 5}]}],
)
def test_a_season_answer_of_the_wrong_shape_is_a_missing_still(client, alice, fake_tmdb, payload):
    """Regression: a null or odd episode list raised into a 500."""
    with SessionLocal() as db:
        title_id = seed_title(db, MediaType.tv_show, tmdb_id=1399, title="Game of Thrones")
    fake_tmdb.json["/tv/1399/season/1"] = payload
    r = client.get(f"/images/titles/{title_id}/seasons/1/episodes/1/still", headers=alice[1])
    assert r.status_code == 404


def test_a_credit_without_a_person_id_is_left_out(client, alice, fake_tmdb):
    fake_tmdb.record_film()
    fake_tmdb.json["/movie/603/credits"] = {
        "cast": [{"name": "Nobody", "character": "Extra"}],
        "crew": [],
    }
    title_id = catalog_title_id("film", 603, "The Matrix")
    r = client.get(f"/catalog/{title_id}/credits", headers=alice[1])
    assert r.status_code == 200, r.text
    assert "Nobody" not in r.text


def test_an_isbn_whose_work_the_catalog_cannot_store_is_not_found(client, alice, fake_openlibrary, monkeypatch):
    isbn = "9780141439518"
    fake_openlibrary.record_work()
    fake_openlibrary.json[f"/isbn/{isbn}.json"] = {
        "key": "/books/OL1M",
        "title": "x",
        "works": [{"key": f"/works/{WORK}"}],
    }
    monkeypatch.setattr(catalog_books, "upsert_seen_titles", lambda *a, **kw: {})  # nothing stored
    r = client.get(f"/catalog/isbn/{isbn}", headers=alice[1])
    assert (r.status_code, r.json()["detail"]) == (404, "Not found")


def test_a_tmdb_payload_for_a_title_renar_does_not_hold_is_returned_uncached(fake_tmdb):
    fake_tmdb.record_film(999, FILM | {"id": 999})
    with SessionLocal() as db:
        data = cached_tmdb(db, MediaType.film, 999, fetch=TmdbFetch("details", "/movie/999"))
        assert data["id"] == 999
        assert db.scalars(select(Title).where(Title.tmdb_id == 999)).first() is None


def test_a_book_search_result_with_no_title_is_left_out(client, alice, fake_openlibrary):
    nameless = {k: v for k, v in SEARCH_DOC.items() if k != "title"}
    fake_openlibrary.json["/search.json"] = {"docs": [nameless, SEARCH_DOC]}
    r = client.get("/catalog/search", params={"q": "pride", "type": "book"}, headers=alice[1])
    assert r.status_code == 200, r.text
    assert [row["title"] for row in r.json()] == [SEARCH_DOC["title"]]


def test_a_details_answer_without_its_catalog_key_uses_the_titles_own(client, alice):
    with SessionLocal() as db:
        title_id = seed_title(db, MediaType.film, tmdb_id=603, title="The Matrix")
        user = db.get(User, alice[0]["id"])
        answer = details_answer(db, db.get(Title, title_id), {"title": "The Matrix", "year": 1999}, user=user)
    assert (answer["id"], answer["title"]) == (title_id, "The Matrix")
