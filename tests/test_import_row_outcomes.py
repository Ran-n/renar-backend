#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 22:59:18.336796
Revised: 2026/12/14 22:59:18.598080

Regression tests for how imports count what they could not place: a TV Time film
whose watch date cannot be read is counted as the entry it wrote and as an error,
and a Renar watch on a streaming service is named by its real cause (TMDB not
listing it, or TMDB being down), with TMDB's outage told apart from "not listed".
"""

from collections import Counter

import pytest
from fastapi import HTTPException

from renar_backend.database import SessionLocal
from renar_backend.models import WatchPlace
from renar_backend.tmdb import watch_providers
from renar_backend.tmdb.watch_providers import ProviderListUnavailable
from renar_backend.users import renar_import_watches, tvtime_import

pytestmark = pytest.mark.regression


def _tvtime_import() -> tvtime_import._Import:
    job = tvtime_import._Import.__new__(tvtime_import._Import)
    job.summary = {"movies": 0, "updated": 0, "skipped": 0, "errors": 0, "unmatched": []}
    job.items_by_movie = {}
    return job


def test_a_film_whose_date_is_unread_is_counted_as_its_entry_and_as_an_error_and_mapped(monkeypatch):
    job = _tvtime_import()
    monkeypatch.setattr(tvtime_import, "_search_movie", lambda name, year: ({"id": 7, "title": "Film"}, False))
    monkeypatch.setattr(tvtime_import, "_upsert_library_entry", lambda req: (5, True, False, False, False))

    def cannot_date(item_id, watched_at, origin):
        raise ValueError("no date")

    monkeypatch.setattr(tvtime_import, "_stamp_film_watch", cannot_date)
    movie = {"year": None, "runtime": None, "watched": True, "watched_at": None}
    result = tvtime_import._process_movie(1, "Film", movie, existing_map={})
    job._record_movie_result("Film", result)
    assert job.summary["movies"] == 1
    assert job.summary["errors"] == 1
    assert job.items_by_movie == {tvtime_import.title_key_of("Film"): 5}


def test_a_film_refused_as_an_error_with_no_entry_is_only_an_error():
    job = _tvtime_import()
    job._record_movie_result("Film", (None, None, False, False, True, False))
    assert (job.summary["errors"], job.summary["skipped"], job.summary["movies"]) == (1, 0, 0)
    assert job.items_by_movie == {}


def test_a_film_already_in_the_library_with_an_unread_date_is_updated_and_an_error():
    job = _tvtime_import()
    job._record_movie_result("Film", (5, None, False, True, True, False))
    assert (job.summary["updated"], job.summary["errors"]) == (1, 1)


@pytest.mark.parametrize(
    ("outage", "reason"),
    [
        (True, "watches on a service TMDB could not be asked about"),
        (False, "watches on a service TMDB does not list"),
    ],
)
def test_a_streaming_watch_names_why_its_service_was_not_stored(monkeypatch, outage, reason):
    def store(db, provider_id, name):
        if outage:
            raise ProviderListUnavailable("TMDB is down")
        return None

    monkeypatch.setattr(renar_import_watches, "store_provider", store)
    dropped: Counter[str] = Counter()
    with SessionLocal() as db:
        place, provider_id = renar_import_watches._place_and_service(
            db, {"place": "streaming", "provider_id": 8}, dropped
        )
    assert (place, provider_id) == (WatchPlace.other, None)
    assert dropped == Counter({reason: 1})


def test_a_tmdb_outage_is_told_apart_from_a_service_tmdb_does_not_list(monkeypatch):
    def tmdb_down():
        raise HTTPException(status_code=503, detail="TMDB is down")

    monkeypatch.setattr(watch_providers, "all_providers", tmdb_down)
    with SessionLocal() as db:
        with pytest.raises(ProviderListUnavailable):
            watch_providers.store_provider(db, 999003, "Offline")
        assert watch_providers.ensure_provider(db, 999003, "Offline") is None
