#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 04:45:27.633387
Revised: 2026/12/24 20:21:42.295056

A title a request finds for a new reference (catalog/titles.py
lock_for_reference) is locked for the request's transaction, so the title
cleanup (catalog/title_gc.py) waits for the request instead of deleting the
title under it. Two sessions and a thread make the interleaving: the cleanup
starts while the request holds the title, and must still be waiting after the
request's reference is written.
"""

import threading
from datetime import timedelta
from types import SimpleNamespace

import pytest
from _catalog_helpers import seed_title
from _waits import PATIENCE_S
from fastapi import HTTPException

from renar_backend.catalog.title_gc import purge_unreferenced_titles
from renar_backend.catalog.titles import TitleSpec, find_or_create_title, lock_for_reference
from renar_backend.database import SessionLocal
from renar_backend.models import LibraryEntry, MediaType, Title, utcnow
from renar_backend.routers import media, title_query

pytestmark = pytest.mark.regression

STUB_TMDB_ID = 700


def _stale_stub(db) -> int:
    title_id = seed_title(db, MediaType.film, tmdb_id=STUB_TMDB_ID, title="An unkept stub")
    db.get(Title, title_id).last_seen_at = utcnow() - timedelta(days=60)
    db.commit()
    return title_id


def _run_cleanup(outcome: list) -> None:
    """The title cleanup in its own session, recording its result or error."""
    try:
        with SessionLocal() as db:
            outcome.append(purge_unreferenced_titles(db))
    except Exception as exc:  # recorded for the test to assert on, not swallowed
        outcome.append(exc)


def test_a_title_found_for_a_new_entry_is_kept_when_the_cleanup_starts_meanwhile(make_user):
    user, _ = make_user("ana")
    with SessionLocal() as db:
        title_id = _stale_stub(db)
    request = SessionLocal()
    outcome: list = []
    try:
        title = find_or_create_title(request, TitleSpec(MediaType.film, tmdb_id=STUB_TMDB_ID, title="An unkept stub"))
        cleanup = threading.Thread(target=_run_cleanup, args=(outcome,))
        cleanup.start()
        cleanup.join(timeout=1)
        assert cleanup.is_alive(), "the cleanup must wait for the request's lock on the title"
        request.add(LibraryEntry(user_id=user["id"], title_id=title.id))
        request.commit()
        cleanup.join(timeout=PATIENCE_S)
        assert not cleanup.is_alive()
    finally:
        request.close()
    assert outcome and not isinstance(outcome[0], Exception), outcome
    with SessionLocal() as db:
        assert db.get(Title, title_id) is not None
        assert db.query(LibraryEntry).filter_by(title_id=title_id).count() == 1


def test_a_title_the_cleanup_deleted_first_is_reported_gone(make_user):
    with SessionLocal() as db:
        title_id = _stale_stub(db)
        held = db.get(Title, title_id)
        assert purge_unreferenced_titles(db) == (1, 0)
    with SessionLocal() as request:
        assert lock_for_reference(request, held) is None
        again = find_or_create_title(request, TitleSpec(MediaType.film, tmdb_id=STUB_TMDB_ID, title="An unkept stub"))
        assert again.id != title_id  # created as new, not a 500 on the deleted row
        request.commit()


def test_a_title_id_the_cleanup_took_before_the_lock_is_404(monkeypatch):
    with SessionLocal() as db:
        title_id = _stale_stub(db)
    monkeypatch.setattr(title_query, "lock_for_reference", lambda db, title: None)
    with SessionLocal() as db, pytest.raises(HTTPException) as refused:
        title_query.find_or_create_named_title(db, SimpleNamespace(title_id=title_id, media_type=None))
    assert refused.value.status_code == 404


def test_an_add_by_title_id_keeps_the_title_when_the_cleanup_starts_during_it(client, alice, monkeypatch):
    _, headers = alice
    with SessionLocal() as db:
        title_id = _stale_stub(db)
    outcome: list = []
    cleanups: list[threading.Thread] = []
    blocked: list[bool] = []
    real_refresh = media.refresh_title_details

    def cleanup_starts_meanwhile(db, title):
        # the add holds the title's lock here, before its entry is written
        cleanup = threading.Thread(target=_run_cleanup, args=(outcome,))
        cleanups.append(cleanup)
        cleanup.start()
        cleanup.join(timeout=1)
        blocked.append(cleanup.is_alive())
        real_refresh(db, title)

    monkeypatch.setattr(media, "refresh_title_details", cleanup_starts_meanwhile)
    response = client.post("/media", json={"media_type": "film", "title_id": title_id}, headers=headers)
    for cleanup in cleanups:
        cleanup.join(timeout=PATIENCE_S)
    assert blocked == [True], "the cleanup must wait for the add's lock"
    assert response.status_code == 201, response.text
    assert not cleanups[0].is_alive()
    assert outcome and not isinstance(outcome[0], Exception), outcome
    with SessionLocal() as db:
        assert db.get(Title, title_id) is not None
