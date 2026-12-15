#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 09:20:52.622173
Revised: 2026/12/15 02:32:11.888233

Episode runtimes (item 62): what a TMDB season payload stores, what an empty
answer keeps, and when an aired season without runtimes is asked again.
"""

import time
from datetime import UTC, date, datetime, timedelta

import pytest

from renar_backend.catalog.runtime import positive_minutes
from renar_backend.database import SessionLocal
from renar_backend.models import Episode, LibraryEntry, TmdbCache
from renar_backend.tmdb import tmdb_episodes, tmdb_store
from renar_backend.tmdb.tmdb_episodes import RUNTIME_RETRY_DAYS, _season_needs_runtimes

pytestmark = pytest.mark.regression


def _show(client, headers) -> int:
    r = client.post("/media", json={"media_type": "tv_show", "title": "Runtimes", "total_episodes": 2}, headers=headers)
    assert r.status_code == 201, r.text
    return r.json()["id"]


def _season_payload(*episodes: tuple[int, int | None]) -> dict:
    return {
        "episodes": [
            {"episode_number": number, "name": f"E{number}", "air_date": "2020-01-01", "runtime": runtime}
            for number, runtime in episodes
        ]
    }


@pytest.mark.parametrize(
    ("value", "expected"),
    [
        (None, None),
        (0, None),
        (-5, None),
        (True, None),
        ("45", None),
        (44.6, 45),
        (45, 45),
        (0.4, None),
        (2**31, None),  # past the column: a provider's error, not a runtime
        (float("nan"), None),
        (float("inf"), None),
    ],
)
def test_positive_minutes(value, expected):
    assert positive_minutes(value) == expected


def test_a_season_payload_stores_each_runtime_and_empty_ones_stay_empty(client, alice):
    _, headers = alice
    item_id = _show(client, headers)
    with SessionLocal() as db:
        title = db.get(LibraryEntry, item_id).title_ref
        tmdb_episodes.sync_episodes(db, title, 1, data=_season_payload((1, 42), (2, 0), (3, None), (4, -3)))
        db.commit()
    with SessionLocal() as db:
        stored = {e.episode_number: e.runtime_minutes for e in db.query(Episode).order_by(Episode.episode_number)}
    assert stored == {1: 42, 2: None, 3: None, 4: None}


def test_an_empty_answer_never_erases_a_known_runtime(client, alice):
    _, headers = alice
    item_id = _show(client, headers)
    with SessionLocal() as db:
        title = db.get(LibraryEntry, item_id).title_ref
        tmdb_episodes.sync_episodes(db, title, 1, data=_season_payload((1, 50)))
        db.commit()
        tmdb_episodes.sync_episodes(db, title, 1, data=_season_payload((1, None)))
        db.commit()
        episode = db.query(Episode).filter(Episode.title_id == title.id).one()
        assert episode.runtime_minutes == 50


def test_a_season_with_no_runtime_is_asked_again_only_after_thirty_days(client, alice):
    _, headers = alice
    item_id = _show(client, headers)
    with SessionLocal() as db:
        title = db.get(LibraryEntry, item_id).title_ref
        tmdb_episodes.sync_episodes(db, title, 1, data=_season_payload((1, None)))
        db.commit()
        assert _season_needs_runtimes(db, title, 1) is True  # no cache row yet
        db.add(
            TmdbCache(
                title_id=title.id,
                kind="season",
                season=1,
                language="en",
                payload={},
                fetched_at=datetime.now(UTC) - timedelta(days=RUNTIME_RETRY_DAYS - 1),
            )
        )
        db.commit()
        assert _season_needs_runtimes(db, title, 1) is False
        db.query(TmdbCache).filter(TmdbCache.title_id == title.id).update({
            "fetched_at": datetime.now(UTC) - timedelta(days=RUNTIME_RETRY_DAYS + 1)
        })
        db.commit()
        assert _season_needs_runtimes(db, title, 1) is True


def test_a_season_with_a_runtime_is_not_asked_again(client, alice):
    _, headers = alice
    item_id = _show(client, headers)
    with SessionLocal() as db:
        title = db.get(LibraryEntry, item_id).title_ref
        tmdb_episodes.sync_episodes(db, title, 1, data=_season_payload((1, 40)))
        db.commit()
        assert _season_needs_runtimes(db, title, 1) is False


def _aired_season_without_runtimes(db, title) -> None:
    title.tmdb_id = 9100 + (title.id or 0) % 100
    title.total_seasons = 1
    db.add(Episode(title_id=title.id, season=1, episode_number=1, air_date=date(2020, 1, 1)))
    db.commit()


def _counting_tmdb(monkeypatch, payload: dict) -> list[str]:
    calls: list[str] = []

    def fake_get(path, params=None):
        calls.append(path)
        return payload

    monkeypatch.setattr(tmdb_store, "tmdb_get", fake_get)
    return calls


def test_an_aired_season_without_runtimes_is_fetched_once_and_not_again_within_thirty_days(client, alice, monkeypatch):
    _, headers = alice
    item_id = _show(client, headers)
    with SessionLocal() as db:
        title = db.get(LibraryEntry, item_id).title_ref
        _aired_season_without_runtimes(db, title)
        calls = _counting_tmdb(monkeypatch, _season_payload((1, None)))
        tmdb_episodes.sync_show_episodes(db, title)
        assert len(calls) == 1  # no runtime anywhere: asked once
        tmdb_episodes.sync_show_episodes(db, title)
        assert len(calls) == 1  # cached less than thirty days ago: not asked again


def test_the_season_is_asked_again_after_thirty_days_and_the_deadline_is_respected(client, alice, monkeypatch):
    _, headers = alice
    item_id = _show(client, headers)
    with SessionLocal() as db:
        title = db.get(LibraryEntry, item_id).title_ref
        _aired_season_without_runtimes(db, title)
        calls = _counting_tmdb(monkeypatch, _season_payload((1, None)))
        tmdb_episodes.sync_show_episodes(db, title)
        db.query(TmdbCache).filter(TmdbCache.title_id == title.id).update({
            "fetched_at": datetime.now(UTC) - timedelta(days=RUNTIME_RETRY_DAYS + 1)
        })
        db.commit()
        tmdb_episodes.sync_show_episodes(db, title)
        assert len(calls) == 2  # older than the retry window: asked again

        db.query(TmdbCache).filter(TmdbCache.title_id == title.id).update({
            "fetched_at": datetime.now(UTC) - timedelta(days=RUNTIME_RETRY_DAYS + 1)
        })
        db.commit()
        tmdb_episodes.sync_show_episodes(db, title, deadline=time.monotonic() - 1)
        assert len(calls) == 2  # the deadline has passed: no season is started


class _SteppingClock:
    """A stand-in for the `time` module whose monotonic clock the test moves by hand."""

    def __init__(self) -> None:
        self.now = 0.0

    def monotonic(self) -> float:
        return self.now


def test_a_deadline_passed_during_a_runtime_fetch_leaves_the_next_season_for_later(client, alice, monkeypatch):
    # Given two aired seasons without runtimes and a deadline that passes during the first fetch
    _, headers = alice
    item_id = _show(client, headers)
    clock = _SteppingClock()
    monkeypatch.setattr(tmdb_episodes, "time", clock)
    calls: list[str] = []

    def slow_get(path, params=None):
        calls.append(path)
        clock.now = 100.0
        return _season_payload((1, None))

    monkeypatch.setattr(tmdb_store, "tmdb_get", slow_get)
    with SessionLocal() as db:
        title = db.get(LibraryEntry, item_id).title_ref
        _aired_season_without_runtimes(db, title)
        title.total_seasons = 2
        db.add(Episode(title_id=title.id, season=2, episode_number=1, air_date=date(2020, 2, 1)))
        db.commit()
        # When the sync runs with a deadline the first fetch overruns
        tmdb_episodes.sync_show_episodes(db, title, deadline=50.0)
    # Then only the first season was asked; the second waits for the next pass
    assert calls == [f"/tv/{title.tmdb_id}/season/1"]
