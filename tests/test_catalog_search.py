#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 20:38:09.341743
Revised: 2026/12/20 21:49:11.446152

The catalog's lists (item 85): search, trending and popular for each kind of
title. Films and series come from TMDB, books from Open Library. Every answer
names its title by Renar id and its kind by ``type``; no supplier id appears.
When TMDB is down a film or series list falls back to the titles Renar holds.
"""

import pytest
from _catalog_helpers import FILM, SEARCH, SHOW, seed_title
from _openlibrary_helpers import SEARCH_DOC, WORK

from renar_backend.database import SessionLocal
from renar_backend.models import MediaType

pytestmark = pytest.mark.regression

_CANDIDATE_KEYS = {"id", "type", "title", "year", "poster_url", "overview", "authors", "page_count"} | {
    "vote_average",
    "vote_count",
}


def _film_search(fake_tmdb):
    fake_tmdb.json["/search/movie"] = SEARCH


def test_a_film_search_names_each_result_by_its_title_id(client, alice, fake_tmdb):
    _film_search(fake_tmdb)
    r = client.get("/catalog/search", params={"q": "matrix", "type": "film"}, headers=alice[1])
    assert r.status_code == 200, r.text
    [row] = r.json()
    assert set(row) == _CANDIDATE_KEYS
    assert (row["type"], row["title"], row["year"]) == ("film", "The Matrix", 1999)
    assert row["poster_url"] == f"/images/titles/{row['id']}/poster?size=w342"
    assert isinstance(row["id"], int)
    assert "tmdb" not in r.text and "tmdb_id" not in r.text
    assert fake_tmdb.calls == ["/search/movie"]


@pytest.mark.parametrize(
    ("votes", "grade"),
    [
        ({"vote_average": 8.2, "vote_count": 27000}, (82, 27000)),
        ({"vote_average": 0, "vote_count": 0}, (None, 0)),
        ({}, (None, 0)),
        ({"vote_average": "high", "vote_count": True}, (None, 0)),
    ],
    ids=["voted", "no votes", "left out", "malformed"],
)
def test_a_result_carries_the_catalogs_own_grade(client, alice, fake_tmdb, votes, grade):
    """Regression: 0.29.0 left the grade out of the lists, so Explore showed none."""
    bare = {key: value for key, value in FILM.items() if not key.startswith("vote_")}
    fake_tmdb.json["/search/movie"] = {"results": [bare | votes]}
    [row] = client.get("/catalog/search", params={"q": "matrix", "type": "film"}, headers=alice[1]).json()
    assert (row["vote_average"], row["vote_count"]) == grade


def test_the_same_film_gets_the_same_title_id_every_time(client, alice, fake_tmdb):
    _film_search(fake_tmdb)
    first = client.get("/catalog/search", params={"q": "m", "type": "film"}, headers=alice[1]).json()
    second = client.get("/catalog/search", params={"q": "m", "type": "film"}, headers=alice[1]).json()
    assert first[0]["id"] == second[0]["id"]


def test_a_series_search_uses_the_tv_endpoint(client, alice, fake_tmdb):
    fake_tmdb.json["/search/tv"] = {
        "results": [{"id": 1399, "name": "Game of Thrones", "first_air_date": "2011-04-17"}]
    }
    r = client.get("/catalog/search", params={"q": "thrones", "type": "series"}, headers=alice[1])
    [row] = r.json()
    assert (row["type"], row["title"], row["year"], row["poster_url"]) == ("series", "Game of Thrones", 2011, None)
    assert fake_tmdb.calls == ["/search/tv"]


def test_a_result_without_a_name_is_left_out(client, alice, fake_tmdb):
    fake_tmdb.json["/search/movie"] = {"results": [{"id": 5}, FILM | {"id": 603}]}
    r = client.get("/catalog/search", params={"q": "matrix", "type": "film"}, headers=alice[1])
    assert [row["title"] for row in r.json()] == ["The Matrix"]


def test_a_search_is_at_most_ten_films(client, alice, fake_tmdb):
    fake_tmdb.json["/search/movie"] = {"results": [FILM | {"id": 1000 + n} for n in range(15)]}
    r = client.get("/catalog/search", params={"q": "many", "type": "film"}, headers=alice[1])
    assert len(r.json()) == 10


def test_a_book_search_goes_to_open_library(client, alice, fake_openlibrary):
    fake_openlibrary.json["/search.json"] = {"docs": [SEARCH_DOC]}
    r = client.get("/catalog/search", params={"q": " pride ", "type": "book", "language": "es"}, headers=alice[1])
    assert r.status_code == 200, r.text
    [row] = r.json()
    assert (row["type"], row["title"], row["year"], row["page_count"]) == ("book", "Pride and Prejudice", 1813, 351)
    assert row["authors"] == [{"name": "Jane Austen"}]
    assert row["poster_url"] == f"/images/titles/{row['id']}/poster?size=w342"
    (url, params) = fake_openlibrary.calls[0]
    assert params["q"] == "pride" and params["lang"] == "es"
    assert "openlibrary" not in r.text and WORK not in r.text


@pytest.mark.parametrize("q", ["", "   "])
def test_an_empty_search_is_422(client, alice, q):
    assert client.get("/catalog/search", params={"q": q, "type": "film"}, headers=alice[1]).status_code == 422


def test_an_unknown_kind_is_422(client, alice):
    assert client.get("/catalog/search", params={"q": "x", "type": "tmdb"}, headers=alice[1]).status_code == 422


def test_a_search_needs_a_signed_in_user(client, fake_tmdb):
    assert client.get("/catalog/search", params={"q": "x", "type": "film"}).status_code == 401


def test_trending_and_popular_for_films_and_series(client, alice, fake_tmdb):
    fake_tmdb.json["/trending/movie/week"] = {"results": [FILM]}
    fake_tmdb.json["/movie/popular"] = {"results": [FILM]}
    fake_tmdb.json["/trending/tv/week"] = {"results": [SHOW]}
    fake_tmdb.json["/tv/popular"] = {"results": [SHOW]}
    for route, kind, title in [
        ("trending", "film", "The Matrix"),
        ("popular", "film", "The Matrix"),
        ("trending", "series", "Game of Thrones"),
        ("popular", "series", "Game of Thrones"),
    ]:
        r = client.get(f"/catalog/{route}", params={"type": kind}, headers=alice[1])
        assert r.status_code == 200, r.text
        assert [row["title"] for row in r.json()] == [title]
        assert r.json()[0]["type"] == kind


def test_trending_books_is_open_librarys_daily_list_and_popular_its_yearly(client, alice, fake_openlibrary):
    fake_openlibrary.json["/trending/daily.json"] = {"works": [SEARCH_DOC]}
    fake_openlibrary.json["/trending/yearly.json"] = {"works": [SEARCH_DOC]}
    assert client.get("/catalog/trending", params={"type": "book"}, headers=alice[1]).json()[0]["type"] == "book"
    assert client.get("/catalog/popular", params={"type": "book"}, headers=alice[1]).json()[0]["type"] == "book"
    assert "/trending/daily.json" in fake_openlibrary.paths()
    assert "/trending/yearly.json" in fake_openlibrary.paths()


def _held(client, headers, title_id: int) -> None:
    """Put a catalog title in the caller's library: the local fallback lists only held titles."""
    r = client.post("/media", json={"media_type": "film", "title_id": title_id}, headers=headers)
    assert r.status_code == 201, r.text


def _held_catalog(client, headers, media_type: MediaType, *, tmdb_id: int, **fields) -> None:
    with SessionLocal() as db:
        title_id = seed_title(db, media_type, tmdb_id=tmdb_id, **fields)
    r = client.post("/media", json={"media_type": media_type.value, "title_id": title_id}, headers=headers)
    assert r.status_code == 201, r.text


def test_when_tmdb_is_down_a_film_search_answers_from_the_titles_renar_holds(client, alice, fake_tmdb):
    fake_tmdb.status = 503
    headers = alice[1]
    _held_catalog(client, headers, MediaType.film, tmdb_id=2001, title="The Matrix Reloaded", year=2003)
    _held_catalog(client, headers, MediaType.film, tmdb_id=2002, title="Unrelated")
    r = client.get("/catalog/search", params={"q": "matrix", "type": "film"}, headers=headers)
    assert r.status_code == 200, r.text
    [row] = r.json()
    assert (row["title"], row["year"], row["poster_url"]) == ("The Matrix Reloaded", 2003, None)


def test_when_tmdb_is_down_trending_answers_from_the_titles_renar_holds(client, alice, fake_tmdb):
    fake_tmdb.status = 502
    _held_catalog(client, alice[1], MediaType.tv_show, tmdb_id=2003, title="Held Show")
    r = client.get("/catalog/trending", params={"type": "series"}, headers=alice[1])
    assert r.status_code == 200, r.text
    assert [row["title"] for row in r.json()] == ["Held Show"]


def test_tmdb_answering_not_found_is_not_a_fallback(client, alice, fake_tmdb):
    """A 404 from TMDB is an answer (no results), not an outage: it is passed on, not hidden."""
    fake_tmdb.json["/search/movie"] = {"results": []}
    assert client.get("/catalog/search", params={"q": "nothing", "type": "film"}, headers=alice[1]).json() == []


def test_open_library_down_is_a_502_naming_the_book_catalog(client, alice, fake_openlibrary):
    from renar_backend.openlibrary.openlibrary_http import OpenLibraryUnavailable

    fake_openlibrary.error = OpenLibraryUnavailable("down")
    r = client.get("/catalog/search", params={"q": "pride", "type": "book"}, headers=alice[1])
    assert (r.status_code, r.json()["detail"]) == (502, "The book catalog is unavailable")


def test_with_no_key_a_film_search_answers_from_the_local_titles(client, alice, fake_tmdb, monkeypatch):
    from renar_backend.config import settings

    monkeypatch.setattr(settings, "tmdb_api_key", "")
    _held_catalog(client, alice[1], MediaType.film, tmdb_id=2004, title="Local Matrix")
    r = client.get("/catalog/search", params={"q": "matrix", "type": "film"}, headers=alice[1])
    assert [row["title"] for row in r.json()] == ["Local Matrix"]
    assert fake_tmdb.calls == []  # no request leaves without a key
