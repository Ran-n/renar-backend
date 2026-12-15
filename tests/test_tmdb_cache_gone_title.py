#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 18:51:08.175474
Revised: 2026/12/14 18:51:08.175474

A title the cache writes a TMDB payload for is locked for that write (catalog/
titles.py lock_for_reference) after the TMDB round trip. A title the title
cleanup deleted during the round trip is a 404, not an IntegrityError (item 5).
"""

from datetime import timedelta

import pytest
from _catalog_helpers import seed_title
from fastapi import HTTPException

from renar_backend.catalog.title_gc import purge_unreferenced_titles
from renar_backend.database import SessionLocal
from renar_backend.models import MediaType, Title, TmdbCache, utcnow
from renar_backend.tmdb import tmdb_store
from renar_backend.tmdb.tmdb_store import TmdbFetch, cached_tmdb

pytestmark = pytest.mark.regression

TMDB_ID = 7701
SEASON = TmdbFetch("season", f"/tv/{TMDB_ID}/season/1", season=1)


def test_a_title_cleaned_up_during_the_tmdb_round_trip_is_404(monkeypatch):
    with SessionLocal() as db:
        title_id = seed_title(db, MediaType.tv_show, tmdb_id=TMDB_ID, title="Gone During Fetch")

    def round_trip_then_cleanup(path, params=None):
        # the title cleanup runs in another session while this request waits on TMDB
        with SessionLocal() as cleanup:
            purge_unreferenced_titles(cleanup, now=utcnow() + timedelta(days=60))
        return {"episodes": []}

    monkeypatch.setattr(tmdb_store, "tmdb_get", round_trip_then_cleanup)
    with SessionLocal() as db, pytest.raises(HTTPException) as caught:
        cached_tmdb(db, MediaType.tv_show, TMDB_ID, fetch=SEASON)
    assert caught.value.status_code == 404
    with SessionLocal() as db:
        assert db.get(Title, title_id) is None
        assert db.query(TmdbCache).filter_by(title_id=title_id).count() == 0


def test_a_title_still_there_after_the_round_trip_gets_its_payload_stored(monkeypatch):
    with SessionLocal() as db:
        title_id = seed_title(db, MediaType.tv_show, tmdb_id=TMDB_ID + 1, title="Kept")
    monkeypatch.setattr(tmdb_store, "tmdb_get", lambda path, params=None: {"episodes": []})
    fetch = TmdbFetch("season", f"/tv/{TMDB_ID + 1}/season/1", season=1)
    with SessionLocal() as db:
        cached_tmdb(db, MediaType.tv_show, TMDB_ID + 1, fetch=fetch)
    with SessionLocal() as db:
        assert db.query(TmdbCache).filter_by(title_id=title_id).count() == 1
