#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 05:58:09.869602
Revised: 2026/12/14 04:44:46.582798

Book <-> screen links from Wikidata (item 75), against recorded SPARQL
answers (trimmed from real ones, 2026-12-10) and a recorded TMDB: a book's
films and series with their match, a film's books, the empty answer stored
as checked, Wikidata down as a 503 with nothing stored, the 30-day refresh,
an id TMDB rejects dropped, and ids checked before any query is built.
"""

import logging
from datetime import timedelta

import httpx
import pytest
from _catalog_helpers import seed_title
from fastapi import HTTPException

from renar_backend.database import SessionLocal
from renar_backend.models import MediaType, Title, TitleAdaptation, utcnow
from renar_backend.openlibrary.openlibrary_http import OpenLibraryNotFound
from renar_backend.wikidata import adaptation_queries, adaptations, link_titles, wikidata_http

pytestmark = pytest.mark.regression

PP = "OL66554W"
LOTR = "OL27448W"
FELLOWSHIP_FILM = "Q127367"
_SCREENS = {
    PP: [
        {"screen": "Q270385", "movie": "4348", "match": "direct"},
        {"screen": "Q940014", "movie": "43818", "match": "direct"},
        {"screen": "Q855673", "tv": "1457", "match": "direct"},
        {"screen": "Q1", "movie": "999999", "match": "direct"},  # TMDB no longer knows it
    ],
    LOTR: [
        {"screen": "Q127367", "movie": "120", "match": "part"},
        {"screen": "Q378913", "movie": "123", "match": "direct"},
    ],
}
_BOOKS = {FELLOWSHIP_FILM: [{"work": LOTR, "match": "part"}, {"work": "OL14933414W", "match": "direct"}]}
_TMDB = {
    "/movie/4348": {"title": "Pride & Prejudice", "release_date": "2005-09-16", "poster_path": "/pp.jpg"},
    "/movie/43818": {"title": "Pride and Prejudice", "release_date": "1940-07-26"},
    "/tv/1457": {"name": "Pride and Prejudice", "first_air_date": "1995-09-24"},
    "/movie/120": {"title": "The Lord of the Rings: The Fellowship of the Ring", "release_date": "2001-12-18"},
    "/movie/123": {"title": "The Lord of the Rings", "release_date": "1978-11-15"},
    "/movie/120/external_ids": {"wikidata_id": FELLOWSHIP_FILM},
}
_WORKS = {
    PP: {"openlibrary_work_id": PP, "title": "Pride and Prejudice"},
    "OL5W": {"openlibrary_work_id": "OL5W", "title": "A book nobody filmed"},
    LOTR: {"openlibrary_work_id": LOTR, "title": "The Lord of the Rings"},
    "OL14933414W": {"openlibrary_work_id": "OL14933414W", "title": "The Fellowship of the Ring"},
}


class _FakeWikidata:
    def __init__(self) -> None:
        self.queries: list[str] = []
        self.status = 200

    def get(self, url, params=None, headers=None):
        query = params["query"]
        self.queries.append(query)
        request = httpx.Request("GET", url)
        if self.status != 200:
            return httpx.Response(self.status, request=request)
        rows = next(
            (r for key, r in {**_SCREENS, **_BOOKS}.items() if f'"{key}"' in query or f"wd:{key} " in query), []
        )
        bindings = [{k: {"type": "literal", "value": v} for k, v in row.items()} for row in rows]
        return httpx.Response(200, json={"results": {"bindings": bindings}}, request=request)

    def build_request(self, method, url, **kwargs):
        return httpx.Request(method, url, params=kwargs.get("params"), headers=kwargs.get("headers"))

    def send(self, request, stream=False):
        """The streamed protocol the query uses: answered the same way as ``get``."""
        return self.get(str(request.url.copy_with(query=None)), params=dict(request.url.params))


def _tmdb_get(path, params=None):
    if path not in _TMDB:
        raise HTTPException(status_code=404, detail="Not found on TMDB")
    return _TMDB[path]


def _work(work_id, lang="en"):
    if work_id not in _WORKS:
        raise OpenLibraryNotFound(work_id)
    base = _WORKS[work_id]
    return {**base, "year": None, "authors": [], "page_count": None, "poster_url": None, "overview": None, "genres": []}


@pytest.fixture
def wikidata(monkeypatch):
    fake = _FakeWikidata()
    monkeypatch.setattr(wikidata_http, "http_client", fake)
    monkeypatch.setattr(link_titles, "tmdb_get", _tmdb_get)
    monkeypatch.setattr(link_titles.openlibrary_api, "work", _work)
    monkeypatch.setattr("renar_backend.upstream_retry.time.sleep", lambda s: None)
    return fake


def _title_for(kind: MediaType, key) -> int:
    """The Renar id of a catalog title, seeded from the recorded names when nobody made it yet."""
    with SessionLocal() as db:
        found = (
            db.query(Title)
            .filter(
                Title.media_type == kind,
                Title.openlibrary_work_id == key if kind == MediaType.book else Title.tmdb_id == key,
            )
            .first()
        )
        if found is not None:
            return found.id
        name = _WORKS.get(key, {}).get("title", str(key))
        return seed_title(
            db, kind, title=name, **({"openlibrary_work_id": key} if kind == MediaType.book else {"tmdb_id": key})
        )


def _book_page(client, headers, work: str):
    return client.get(f"/catalog/{_title_for(MediaType.book, work)}/adaptations", headers=headers)


def _screen_page(client, headers, tmdb_id: int, *, kind: str = "film"):
    return client.get(f"/catalog/{_title_for(MediaType(kind), tmdb_id)}/adaptations", headers=headers)


def _as_keys(rows: list[dict]) -> list[dict]:
    """Each answer row with the catalog keys its title has, for the checks below."""
    with SessionLocal() as db:
        out = []
        for row in rows:
            title = db.get(Title, row["id"])
            out.append(
                row
                | {
                    "media_type": title.media_type.value,
                    "tmdb_id": title.tmdb_id,
                    "openlibrary_work_id": title.openlibrary_work_id,
                    "title_id": row["id"],
                }
            )
        return out


def test_a_book_lists_its_films_and_series(client, alice, wikidata, caplog):
    with caplog.at_level(logging.INFO, logger="renar_backend.wikidata.adaptations"):
        r = _book_page(client, alice[1], PP)
    assert r.status_code == 200
    assert [(a["media_type"], a["tmdb_id"], a["year"], a["match"]) for a in _as_keys(r.json())] == [
        ("film", 43818, 1940, "direct"),
        ("tv_show", 1457, 1995, "direct"),
        ("film", 4348, 2005, "direct"),
    ]
    first = _as_keys(r.json())[2]
    assert first["poster_url"] == f"/images/titles/{first['id']}/poster?size=w342" and first["in_library"] is False
    assert any("999999" in rec.getMessage() for rec in caplog.records)  # the id TMDB rejects is dropped


def test_a_second_view_reads_the_database(client, alice, wikidata):
    _book_page(client, alice[1], PP)
    wikidata_http._cache.clear()
    client.post("/media", json={"media_type": "film", "title_id": _title_for(MediaType.film, 4348)}, headers=alice[1])
    again = _book_page(client, alice[1], PP).json()
    assert len(wikidata.queries) == 1
    assert [a["in_library"] for a in again] == [False, False, True]


def test_a_volume_film_is_a_part_match(client, alice, wikidata):
    r = _book_page(client, alice[1], LOTR)
    assert {(a["tmdb_id"], a["match"]) for a in _as_keys(r.json())} == {(120, "part"), (123, "direct")}


def test_a_film_lists_the_books_it_is_based_on(client, alice, wikidata):
    r = _screen_page(client, alice[1], 120, kind="film")
    assert r.status_code == 200
    assert {(a["media_type"], a["openlibrary_work_id"], a["match"]) for a in _as_keys(r.json())} == {
        ("book", LOTR, "part"),
        ("book", "OL14933414W", "direct"),
    }
    with SessionLocal() as db:
        film = db.query(Title).filter(Title.tmdb_id == 120).one()
        assert film.wikidata_id == FELLOWSHIP_FILM and film.adaptations_checked_at is not None


def test_both_sides_read_the_same_rows(client, alice, wikidata):
    _screen_page(client, alice[1], 120, kind="film")
    with SessionLocal() as db:
        assert db.query(TitleAdaptation).count() == 2


def test_a_book_wikidata_knows_nothing_of_is_stored_as_checked(client, alice, wikidata):
    assert _book_page(client, alice[1], "OL5W").json() == []
    assert _book_page(client, alice[1], "OL5W").json() == []
    assert len(wikidata.queries) == 1
    assert _book_page(client, alice[1], "OL6W").json() == []  # the links are Wikidata's: the title alone is enough


def test_wikidata_down_is_503_and_stores_nothing(client, alice, wikidata, caplog):
    wikidata.status = 503
    with caplog.at_level(logging.WARNING, logger="renar_backend.wikidata.wikidata_http"):
        r = _book_page(client, alice[1], LOTR)
    assert r.status_code == 503 and r.json() == {"detail": "Adaptations are unavailable right now"}
    assert any(rec.levelno == logging.WARNING for rec in caplog.records)
    with SessionLocal() as db:
        assert db.query(Title).filter(Title.adaptations_checked_at.isnot(None)).count() == 0
        assert db.query(TitleAdaptation).count() == 0


def test_wikidata_timing_out_is_503(client, alice, wikidata, monkeypatch):
    def _slow(url, params=None, headers=None):
        raise httpx.ReadTimeout("slow")

    monkeypatch.setattr(wikidata, "get", _slow)
    r = _screen_page(client, alice[1], 120, kind="film")
    assert r.status_code == 503


def _age(days: int) -> None:
    with SessionLocal() as db:
        for title in db.query(Title).filter(Title.adaptations_checked_at.isnot(None)):
            title.adaptations_checked_at = utcnow() - timedelta(days=days)
        db.commit()


def test_links_older_than_30_days_are_fetched_again(client, alice, wikidata):
    _book_page(client, alice[1], LOTR)
    _age(29)
    wikidata_http._cache.clear()
    _book_page(client, alice[1], LOTR)
    assert len(wikidata.queries) == 1
    _age(31)
    _book_page(client, alice[1], LOTR)  # served from the rows, refreshed after the response
    assert len(wikidata.queries) == 2


def test_the_daily_task_refreshes_the_oldest(client, alice, wikidata):
    _book_page(client, alice[1], LOTR)
    _screen_page(client, alice[1], 120, kind="film")
    _age(40)
    wikidata_http._cache.clear()
    with SessionLocal() as db:
        assert adaptations.refresh_oldest(db, limit=1) == 1
        assert adaptations.refresh_oldest(db) == 1
        assert adaptations.refresh_oldest(db) == 0


def test_a_title_id_nobody_issued_is_404(client, alice, wikidata):
    assert client.get("/catalog/999999/adaptations", headers=alice[1]).status_code == 404


def test_a_film_tmdb_doesnt_know_has_no_books(client, alice, wikidata):
    assert _as_keys(_screen_page(client, alice[1], 7, kind="film").json()) == []


def test_a_film_without_a_wikidata_item_has_no_books(client, alice, wikidata):
    _TMDB["/movie/123/external_ids"] = {"wikidata_id": None}
    try:
        r = _screen_page(client, alice[1], 123, kind="film")
    finally:
        del _TMDB["/movie/123/external_ids"]
    assert _as_keys(r.json()) == [] and wikidata.queries == []


@pytest.mark.parametrize("bad", ["OL1W} UNION {", "OL1W%7D", "Q1", "ol1w"])
def test_a_malformed_work_id_is_422_before_any_query(client, alice, wikidata, bad):
    assert client.get(f"/catalog/{bad}/adaptations", headers=alice[1]).status_code in (404, 422)
    assert wikidata.queries == []


def test_the_queries_take_only_checked_ids():
    with pytest.raises(ValueError):
        adaptation_queries.screens_of_book_query('OL1W" } UNION { ?x ?y ?z')
    with pytest.raises(ValueError):
        adaptation_queries.books_of_screen_query("Q1 . ?x")
    assert '"OL1W"' in adaptation_queries.screens_of_book_query("OL1W")


def test_rows_keep_the_closest_match_and_drop_junk():
    rows = [
        {"movie": "5", "match": "whole"},
        {"movie": "5", "match": "direct"},
        {"tv": "x", "match": "direct"},
        {"movie": "6", "match": "sideways"},
        {"movie": "²", "match": "direct"},  # a digit, but not an ASCII one
    ]
    assert adaptation_queries.screen_rows(rows) == [("film", 5, "direct")]
    books = [
        {"work": "OL1W", "match": "part"},
        {"work": "OL1W", "match": "direct"},
        {"work": "OL1M", "match": "direct"},
    ]
    assert adaptation_queries.book_rows(books) == [("OL1W", "direct")]


def test_a_merged_screen_title_keeps_its_links(client, alice, wikidata):
    from renar_backend.catalog.title_merge import merge_titles

    _screen_page(client, alice[1], 120, kind="film")
    with SessionLocal() as db:
        film = db.query(Title).filter(Title.tmdb_id == 120).one()
        twin = Title(media_type=MediaType.film, title="Fellowship", title_key="fellowship")
        db.add(twin)
        db.flush()
        merge_titles(db, loser=film, winner=twin)
        db.commit()
        assert {row.adaptation_title_id for row in db.query(TitleAdaptation)} == {twin.id}
