#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 07:22:59.692922
Revised: 2026/12/14 04:44:47.177849

Wikidata's edge paths (item 75) the feature tests don't reach: answers that
aren't usable, the query cache, a TMDB failure other than a 404, a typed
screen title and a self-link, a work Open Library doesn't know, and a
background or daily refresh that fails.
"""

from datetime import timedelta

import httpx
import pytest
from fastapi import HTTPException
from test_adaptations import (
    LOTR,
    _as_keys,
    _book_page,
    _screen_page,
    wikidata,  # noqa: F401 wikidata: the fixture, read through wd
)

from renar_backend.database import SessionLocal
from renar_backend.models import MediaType, Title, TitleAdaptation, utcnow
from renar_backend.openlibrary.openlibrary_http import OpenLibraryNotFound, OpenLibraryUnavailable
from renar_backend.routers import catalog_adaptations as adaptations_router
from renar_backend.wikidata import adaptations, link_titles, wikidata_http

pytestmark = pytest.mark.regression


@pytest.fixture
def wd(wikidata):  # noqa: F811 the imported fixture
    return wikidata


class _Answer:
    def __init__(self, **response) -> None:
        self.response = response
        self.calls = 0

    def get(self, url, params=None, headers=None):
        self.calls += 1
        return httpx.Response(200, request=httpx.Request("GET", url), **self.response)

    def build_request(self, method, url, **kwargs):
        return httpx.Request(method, url, params=kwargs.get("params"), headers=kwargs.get("headers"))

    def send(self, request, stream=False):
        return self.get(str(request.url.copy_with(query=None)), params=dict(request.url.params))


@pytest.mark.parametrize(
    "response",
    [{"content": b"not json"}, {"json": {"head": {}}}, {"json": {"results": {"bindings": {"a": 1}}}}],
)
def test_an_unusable_wikidata_answer_is_unavailable(monkeypatch, response):
    monkeypatch.setattr(wikidata_http, "http_client", _Answer(**response))
    with pytest.raises(wikidata_http.WikidataUnavailable):
        wikidata_http.sparql("SELECT 1")


def test_the_same_query_is_asked_once(monkeypatch):
    answer = _Answer(json={"results": {"bindings": [{"x": {"value": "1"}, "y": "junk"}]}})
    monkeypatch.setattr(wikidata_http, "http_client", answer)
    assert wikidata_http.sparql("SELECT 2") == wikidata_http.sparql("SELECT 2") == [{"x": "1"}]
    assert answer.calls == 1


def test_a_tmdb_failure_other_than_404_is_raised(wd, monkeypatch):
    def _down(path, params=None):
        raise HTTPException(status_code=502, detail="Could not reach TMDB")

    monkeypatch.setattr(link_titles, "tmdb_get", _down)
    with SessionLocal() as db, pytest.raises(HTTPException):
        adaptations.screen_title(db, MediaType.film, 120)


def test_a_typed_screen_title_and_a_self_link_have_no_links(wd):
    with SessionLocal() as db:
        typed = Title(media_type=MediaType.film, title="Home video", title_key="home video")
        db.add(typed)
        db.flush()
        adaptations.refresh_screen(db, typed)
        adaptations._store(db, adaptations._Links([(typed.id, typed.id, "direct")], prune=True), typed, stamp=True)
        db.commit()
        assert db.query(TitleAdaptation).count() == 0 and typed.adaptations_checked_at is not None


def test_a_work_open_library_doesnt_know_is_dropped_from_a_films_books(client, alice, wd, monkeypatch):
    real = link_titles.openlibrary_api.work

    def _work(work_id, lang="en"):
        if work_id == LOTR:
            raise OpenLibraryNotFound(work_id)
        return real(work_id, lang)

    monkeypatch.setattr(link_titles.openlibrary_api, "work", _work)
    r = _screen_page(client, alice[1], 120)
    assert [b["openlibrary_work_id"] for b in _as_keys(r.json())] == ["OL14933414W"]


def _stale_lotr(client, alice) -> int:
    _book_page(client, alice[1], LOTR)
    with SessionLocal() as db:
        book = db.query(Title).filter(Title.openlibrary_work_id == LOTR).one()
        book.adaptations_checked_at = utcnow() - timedelta(days=40)
        db.commit()
        return book.id


def test_a_failing_background_refresh_keeps_the_rows(client, alice, wd, caplog):
    book_id = _stale_lotr(client, alice)
    wikidata_http._cache.clear()
    wd.status = 503
    adaptations_router._refresh_later(book_id)
    adaptations_router._refresh_later(10**6)  # gone meanwhile: nothing to do
    assert "adaptations refresh of title" in caplog.text
    with SessionLocal() as db:
        assert db.query(TitleAdaptation).count() == 2


def test_the_daily_refresh_skips_a_title_that_fails(client, alice, wd, monkeypatch, caplog):
    _stale_lotr(client, alice)

    def _fails(db, title):
        raise HTTPException(status_code=404, detail="Not found on TMDB")

    monkeypatch.setattr(adaptations, "refresh", _fails)
    with SessionLocal() as db:
        assert adaptations.refresh_oldest(db) == 0
    assert "skipped" in caplog.text


def test_the_daily_refresh_skips_a_title_deleted_meanwhile(client, alice, wd, monkeypatch):
    _stale_lotr(client, alice)
    with SessionLocal() as db:
        monkeypatch.setattr(db, "get", lambda *args, **kwargs: None)  # the cleanup took it after the query
        assert adaptations.refresh_oldest(db) == 0


def test_a_background_refresh_with_the_book_catalog_down_is_logged(client, alice, wd, monkeypatch, caplog):
    book_id = _stale_lotr(client, alice)

    def _down(db, title):
        raise OpenLibraryUnavailable("down")

    monkeypatch.setattr(adaptations, "refresh", _down)
    adaptations_router._refresh_later(book_id)
    assert "adaptations refresh of title" in caplog.text
