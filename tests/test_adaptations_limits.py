#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 03:19:03.571400
Revised: 2026/12/14 18:58:46.260006

Bounds on the Wikidata links (item 75, catalog slice): a first view creates at
most SYNC_NEW_TITLES titles and refreshes the rest in the background; titles
already stored cost nothing against the cap; the queries are ordered and a cut
answer is logged; a failing title is due again after RETRY_AFTER, not at the
head of the queue; a query waiting for a slot gives up; a title has one
background refresh queued at a time; a missing name or edition list is logged.
"""

import logging
import threading
import time
from datetime import timedelta
from types import SimpleNamespace

import httpx
import pytest
from _catalog_helpers import seed_title
from _query_count import recorded_queries
from fastapi import HTTPException

from renar_backend.database import SessionLocal
from renar_backend.models import AdaptationMatch, MediaType, Title, TitleAdaptation, utcnow
from renar_backend.openlibrary.openlibrary_http import OpenLibraryNotFound, OpenLibraryUnavailable
from renar_backend.routers import _book_editions, catalog_adaptations
from renar_backend.wikidata import adaptation_queries, adaptations, link_titles, wikidata_http
from renar_backend.wikidata.adaptations import REFRESH_AFTER, SYNC_NEW_TITLES

pytestmark = pytest.mark.regression

SCREEN = 120
SCREEN_ITEM = "Q127367"


def _work(work_id, lang="en"):
    return {
        "openlibrary_work_id": work_id,
        "title": f"Book {work_id}",
        "year": None,
        "authors": [],
        "page_count": None,
        "poster_url": None,
        "overview": None,
        "genres": [],
    }


@pytest.fixture
def named(monkeypatch):
    """Wikidata's rows for every query (the list the test fills), Open Library
    answering any work, and no sleeping between retries."""
    rows: list[dict] = []
    monkeypatch.setattr(adaptations, "sparql", lambda query: rows)
    monkeypatch.setattr(link_titles.openlibrary_api, "work", _work)
    monkeypatch.setattr("renar_backend.upstream_retry.time.sleep", lambda s: None)
    return rows


def _names(rows: list[dict], works: list[str]) -> None:
    rows[:] = [{"work": work, "match": "direct"} for work in works]


def _screen(db) -> int:
    screen_id = seed_title(db, MediaType.film, tmdb_id=SCREEN, title="The Fellowship")
    db.get(Title, screen_id).wikidata_id = SCREEN_ITEM
    db.commit()
    return screen_id


class _Tasks:
    """Stands in for BackgroundTasks: records what was queued."""

    def __init__(self) -> None:
        self.added: list[tuple] = []

    def add_task(self, func, *args) -> None:
        self.added.append((func, args))


def test_a_first_view_creates_the_cap_and_queues_the_rest(client, alice, named, monkeypatch):
    _, headers = alice
    _names(named, [f"OL{i}W" for i in range(1, SYNC_NEW_TITLES + 4)])
    queued: list[int] = []
    # the stand-in never frees the slot the real refresh frees, so the queue set is this test's own
    monkeypatch.setattr(catalog_adaptations, "_refreshing", {})
    monkeypatch.setattr(catalog_adaptations, "_refresh_later", queued.append)
    with SessionLocal() as db:
        screen_id = _screen(db)
    response = client.get(f"/catalog/{screen_id}/adaptations", headers=headers)
    assert response.status_code == 200
    assert len(response.json()) == SYNC_NEW_TITLES
    assert queued == [screen_id]  # the rest is for the background refresh
    with SessionLocal() as db:
        assert db.get(Title, screen_id).adaptations_checked_at is None  # not stamped: the rest is still owed
        assert db.query(Title).filter(Title.media_type == MediaType.book).count() == SYNC_NEW_TITLES


def test_titles_already_stored_are_linked_without_counting_against_the_cap(named):
    known = [f"OL{i}W" for i in range(1, 4)]
    new = [f"OL{i}W" for i in range(4, 7)]
    with SessionLocal() as db:
        for work in known:
            seed_title(db, MediaType.book, openlibrary_work_id=work, title=work)
        screen_id = _screen(db)
    _names(named, known + new)
    with SessionLocal() as db:
        complete = adaptations.refresh_screen(db, db.get(Title, screen_id), max_new=1)
    assert complete is False
    with SessionLocal() as db:
        assert db.query(TitleAdaptation).filter(TitleAdaptation.adaptation_title_id == screen_id).count() == 4
        assert db.get(Title, screen_id).adaptations_checked_at is None
    with SessionLocal() as db:
        assert adaptations.refresh_screen(db, db.get(Title, screen_id)) is True
    with SessionLocal() as db:
        assert db.query(TitleAdaptation).filter(TitleAdaptation.adaptation_title_id == screen_id).count() == 6
        assert db.get(Title, screen_id).adaptations_checked_at is not None


def test_the_queries_are_ordered_so_a_cut_answer_is_the_same_every_run():
    for query in (adaptation_queries.books_of_screen_query("Q1"), adaptation_queries.screens_of_book_query("OL1W")):
        assert "ORDER BY" in query
        assert f"LIMIT {adaptation_queries.ROW_LIMIT}" in query


def test_a_full_answer_is_logged_as_cut(named, caplog):
    _names(named, [f"OL{i}W" for i in range(1, adaptation_queries.ROW_LIMIT + 1)])
    with SessionLocal() as db:
        screen_id = _screen(db)
    with caplog.at_level(logging.WARNING, logger="renar_backend.wikidata.adaptations"), SessionLocal() as db:
        assert adaptations.refresh_screen(db, db.get(Title, screen_id), max_new=0) is False
    assert "row limit" in caplog.text


def test_a_failing_title_is_due_again_after_a_retry_interval_not_at_the_head(monkeypatch):
    now = utcnow()
    with SessionLocal() as db:
        failing = seed_title(db, MediaType.film, tmdb_id=1, title="Failing")
        healthy = seed_title(db, MediaType.film, tmdb_id=2, title="Healthy")
        db.get(Title, failing).adaptations_checked_at = now - REFRESH_AFTER - timedelta(days=2)
        db.get(Title, healthy).adaptations_checked_at = now - REFRESH_AFTER - timedelta(days=1)
        db.commit()

    def refresh(db, title, **_kw):
        if title.id == failing:
            raise HTTPException(status_code=502, detail="Could not reach TMDB")
        title.adaptations_checked_at = utcnow()
        db.commit()
        return True

    monkeypatch.setattr(adaptations, "refresh", refresh)
    with SessionLocal() as db:
        assert adaptations.refresh_oldest(db, limit=1) == 0  # the oldest one fails
    with SessionLocal() as db:
        assert adaptations.refresh_oldest(db, limit=1) == 1  # so the next run reaches the healthy one
    with SessionLocal() as db:
        assert adaptations.refresh_oldest(db) == 0  # the failing one waits out RETRY_AFTER
        assert db.get(Title, failing).adaptations_checked_at > utcnow() - REFRESH_AFTER  # not due yet


@pytest.mark.parametrize("outage", [wikidata_http.WikidataUnavailable, OpenLibraryUnavailable])
def test_an_outage_ends_the_run_but_the_title_it_hit_waits_its_retry(monkeypatch, outage):
    now = utcnow()
    with SessionLocal() as db:
        failing = seed_title(db, MediaType.film, tmdb_id=1, title="Failing")
        db.get(Title, failing).adaptations_checked_at = now - REFRESH_AFTER - timedelta(days=2)
        db.commit()

    def refresh(db, title, **_kw):
        raise outage("down")

    monkeypatch.setattr(adaptations, "refresh", refresh)
    with SessionLocal() as db, pytest.raises(outage):
        adaptations.refresh_oldest(db)
    with SessionLocal() as db:
        assert db.get(Title, failing).adaptations_checked_at > utcnow() - REFRESH_AFTER  # not due again yet


def test_an_unexpected_error_on_one_title_is_logged_deferred_and_the_run_goes_on(monkeypatch, caplog):
    now = utcnow()
    with SessionLocal() as db:
        broken = seed_title(db, MediaType.film, tmdb_id=1, title="Broken")
        healthy = seed_title(db, MediaType.film, tmdb_id=2, title="Healthy")
        db.get(Title, broken).adaptations_checked_at = now - REFRESH_AFTER - timedelta(days=2)
        db.get(Title, healthy).adaptations_checked_at = now - REFRESH_AFTER - timedelta(days=1)
        db.commit()

    def refresh(db, title, **_kw):
        if title.id == broken:
            raise ValueError("a row Wikidata sent that no code expects")
        title.adaptations_checked_at = utcnow()
        db.commit()
        return True

    monkeypatch.setattr(adaptations, "refresh", refresh)
    with (
        caplog.at_level(logging.ERROR, logger="renar_backend.wikidata.adaptations"),
        SessionLocal() as db,
        pytest.raises(adaptations.AdaptationRefreshFailed),  # recorded as a failed run, after the others
    ):
        adaptations.refresh_oldest(db)
    assert "failed, retried" in caplog.text and "ValueError" in caplog.text  # logged with its traceback
    with SessionLocal() as db:
        assert db.get(Title, healthy).adaptations_checked_at > now - REFRESH_AFTER  # the healthy one was refreshed
        assert db.get(Title, broken).adaptations_checked_at > utcnow() - REFRESH_AFTER  # the broken one waits


def test_a_query_waiting_for_a_slot_gives_up_after_the_wait(monkeypatch):
    slots = threading.BoundedSemaphore(1)
    slots.acquire()  # held by a query that is sleeping through its retries
    sent: list[str] = []

    class _Recorder:
        def get(self, url, **_kw):
            sent.append(url)
            return httpx.Response(200, json={"results": {"bindings": []}}, request=httpx.Request("GET", url))

        def build_request(self, method, url, **kwargs):
            return httpx.Request(method, url, params=kwargs.get("params"), headers=kwargs.get("headers"))

        def send(self, request, stream=False):
            return self.get(str(request.url.copy_with(query=None)))

    monkeypatch.setattr(wikidata_http, "_in_flight", slots)
    monkeypatch.setattr(wikidata_http, "SLOT_WAIT_SECONDS", 0.05)
    monkeypatch.setattr(wikidata_http, "http_client", _Recorder())
    try:
        with pytest.raises(wikidata_http.WikidataUnavailable):
            wikidata_http.sparql("SELECT ?x WHERE { ?x ?y ?z } LIMIT 3")
    finally:
        slots.release()
    assert sent == []


def test_a_title_has_one_background_refresh_queued_at_a_time(monkeypatch):
    monkeypatch.setattr(catalog_adaptations, "_refreshing", {})
    tasks = _Tasks()
    catalog_adaptations._queue_refresh(tasks, 7)
    catalog_adaptations._queue_refresh(tasks, 7)
    assert len(tasks.added) == 1
    catalog_adaptations._refresh_later(7)  # runs (no such title: nothing to do) and frees the slot
    assert 7 not in catalog_adaptations._refreshing
    catalog_adaptations._queue_refresh(tasks, 7)
    assert len(tasks.added) == 2


def test_a_full_queue_leaves_the_title_for_a_later_view(monkeypatch, caplog):
    now = time.monotonic()
    full = {title: now for title in range(1000, 1000 + catalog_adaptations.MAX_REFRESHES_QUEUED)}
    monkeypatch.setattr(catalog_adaptations, "_refreshing", full)
    tasks = _Tasks()
    with caplog.at_level(logging.INFO, logger="renar_backend.routers.catalog_adaptations"):
        catalog_adaptations._queue_refresh(tasks, 7)
    assert tasks.added == []
    assert "refreshed on a later view" in caplog.text


def test_a_screen_with_no_name_at_tmdb_is_logged_and_dropped(monkeypatch, caplog):
    monkeypatch.setattr(link_titles, "tmdb_details", lambda *_a, **_kw: {"poster_path": "/x.jpg"})
    with caplog.at_level(logging.INFO, logger="renar_backend.wikidata.link_titles"), SessionLocal() as db:
        assert link_titles.screen_title(db, MediaType.film, 555) is None
    assert "has no name" in caplog.text


def test_an_open_library_work_with_no_editions_is_logged(monkeypatch, caplog):
    def not_found(work_id):
        raise OpenLibraryNotFound(work_id)

    monkeypatch.setattr(_book_editions.openlibrary_api, "editions", not_found)
    item = SimpleNamespace(id=9, title_ref=SimpleNamespace(openlibrary_work_id="OL5W"))
    with caplog.at_level(logging.INFO, logger="renar_backend.routers._book_editions"):
        assert _book_editions.guess_for(None, item, "en") is True  # no edition guessed: nothing to store
    assert "no editions of work OL5W" in caplog.text


def _stored_link(db, book_id: int, screen_id: int) -> None:
    db.add(
        TitleAdaptation(
            source_title_id=book_id,
            adaptation_title_id=screen_id,
            match=AdaptationMatch.direct,
            fetched_at=utcnow(),
        )
    )
    db.commit()


def test_a_cut_answer_keeps_the_links_past_the_cut(named, monkeypatch):
    monkeypatch.setattr(adaptations, "ROW_LIMIT", 3)
    with SessionLocal() as db:
        screen_id = _screen(db)
        old_book = seed_title(db, MediaType.book, openlibrary_work_id="OL99W", title="Read before")
        _stored_link(db, old_book, screen_id)
    _names(named, ["OL1W", "OL2W", "OL3W"])  # exactly the limit: the answer may have been cut
    with SessionLocal() as db:
        adaptations.refresh_screen(db, db.get(Title, screen_id))
    with SessionLocal() as db:
        stored = {row.source_title_id for row in db.query(TitleAdaptation).filter_by(adaptation_title_id=screen_id)}
        assert old_book in stored  # not named by the answer, but the answer was cut: not known to be gone
        assert len(stored) == 4


def test_a_whole_answer_still_removes_a_link_it_no_longer_names(named, monkeypatch):
    monkeypatch.setattr(adaptations, "ROW_LIMIT", 3)
    with SessionLocal() as db:
        screen_id = _screen(db)
        old_book = seed_title(db, MediaType.book, openlibrary_work_id="OL99W", title="Read before")
        _stored_link(db, old_book, screen_id)
    _names(named, ["OL1W", "OL2W"])  # under the limit: the answer is whole
    with SessionLocal() as db:
        adaptations.refresh_screen(db, db.get(Title, screen_id))
    with SessionLocal() as db:
        stored = {row.source_title_id for row in db.query(TitleAdaptation).filter_by(adaptation_title_id=screen_id)}
        assert old_book not in stored
        assert len(stored) == 2


def test_storing_links_is_one_insert_however_many(named):
    _names(named, [f"OL{i}W" for i in range(1, 7)])
    with SessionLocal() as db:
        screen_id = _screen(db)
    with SessionLocal() as db, recorded_queries() as statements:
        adaptations.refresh_screen(db, db.get(Title, screen_id))
    inserts = [s for s in statements if s.lstrip().startswith("INSERT INTO title_adaptations")]
    assert len(inserts) == 1
    with SessionLocal() as db:
        assert db.query(TitleAdaptation).filter_by(adaptation_title_id=screen_id).count() == 6


def test_a_leaked_slot_frees_itself_after_its_timeout(monkeypatch):
    leaked_at = time.monotonic() - catalog_adaptations.REFRESH_SLOT_SECONDS - 1
    monkeypatch.setattr(catalog_adaptations, "_refreshing", {7: leaked_at})
    tasks = _Tasks()
    catalog_adaptations._queue_refresh(tasks, 7)  # the refresh that leaked never ran
    assert len(tasks.added) == 1
    assert catalog_adaptations._refreshing[7] > leaked_at


def test_leaked_slots_cannot_fill_the_queue_for_good(monkeypatch):
    leaked_at = time.monotonic() - catalog_adaptations.REFRESH_SLOT_SECONDS - 1
    leaked = {title: leaked_at for title in range(1000, 1000 + catalog_adaptations.MAX_REFRESHES_QUEUED)}
    monkeypatch.setattr(catalog_adaptations, "_refreshing", leaked)
    tasks = _Tasks()
    catalog_adaptations._queue_refresh(tasks, 7)
    assert len(tasks.added) == 1
    assert len(catalog_adaptations._refreshing) == 1


def test_a_live_slot_is_not_freed_early(monkeypatch):
    queued_at = time.monotonic() - 1
    monkeypatch.setattr(catalog_adaptations, "_refreshing", {7: queued_at})
    tasks = _Tasks()
    catalog_adaptations._queue_refresh(tasks, 7)
    assert tasks.added == []
    assert catalog_adaptations._refreshing[7] == queued_at
