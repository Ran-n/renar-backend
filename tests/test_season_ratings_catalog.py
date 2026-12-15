#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 19:55:03.481537
Revised: 2026/12/10 19:55:03.481537

Season ratings while the episode catalog of a show is not synced yet.
"""

import pytest
from _season_helpers import _EpisodeRef, _episodes, _rate, _SeasonRef, _show, _watch, make_show
from fastapi import HTTPException

from renar_backend.database import SessionLocal
from renar_backend.models import LibraryEntry
from renar_backend.tmdb import tmdb_episodes

pytestmark = pytest.mark.regression


@pytest.fixture
def show(client, alice):
    return make_show(client, alice)


# ---------- a show whose episode catalog isn't synced yet ----------

SEASON_ONE = {
    "episodes": [{"episode_number": 1, "air_date": "2020-01-01"}, {"episode_number": 2, "air_date": "2020-01-08"}]
}


@pytest.fixture
def fresh_show(client, alice):
    """A just-added show: TMDB says it has one season, but nothing has
    synced its episodes into the catalog yet. Returns (item, headers)."""
    _, headers = alice
    item = _show(client, headers)
    db = SessionLocal()
    try:
        db.get(LibraryEntry, item["id"]).title_ref.total_seasons = 1
        db.commit()
    finally:
        db.close()
    return item, headers


def _tmdb_up(monkeypatch) -> list:
    calls: list = []

    def fake(db, media_type, tmdb_id, *, fetch):
        calls.append(fetch.season)
        return SEASON_ONE

    monkeypatch.setattr(tmdb_episodes, "cached_tmdb", fake)
    return calls


def _tmdb_down(monkeypatch) -> None:
    def fake(*args, **kwargs):
        raise HTTPException(status_code=502, detail="TMDB unreachable")

    monkeypatch.setattr(tmdb_episodes, "cached_tmdb", fake)


def test_new_show_syncs_its_catalog_on_the_first_episode_write(client, fresh_show, monkeypatch):
    """Without this a show added moments ago could never have a complete
    season: nothing but Upcoming and the notifier filled its catalog."""
    item, headers = fresh_show
    calls = _tmdb_up(monkeypatch)
    assert _watch(client, headers, _EpisodeRef(item["id"], 1, 1))["season_completed"] is False
    assert _watch(client, headers, _EpisodeRef(item["id"], 1, 2))["season_completed"] is True
    assert calls == [1]  # synced once; later writes find the rows
    assert _rate(client, headers, _SeasonRef(item["id"], 1), rating=80).status_code == 200


def test_episode_write_survives_tmdb_being_down_and_list_syncs_later(client, fresh_show, monkeypatch):
    item, headers = fresh_show
    _tmdb_down(monkeypatch)
    for number in (1, 2):
        assert _watch(client, headers, _EpisodeRef(item["id"], 1, number))["season_completed"] is False
    assert _episodes(client, headers, item["id"])["completed_seasons"] == []
    _tmdb_up(monkeypatch)
    assert _episodes(client, headers, item["id"])["completed_seasons"] == [1]


def test_rating_syncs_the_catalog_before_refusing(client, fresh_show, monkeypatch):
    item, headers = fresh_show
    _tmdb_down(monkeypatch)
    for number in (1, 2):
        _watch(client, headers, _EpisodeRef(item["id"], 1, number))
    assert _rate(client, headers, _SeasonRef(item["id"], 1), rating=80).status_code == 409
    _tmdb_up(monkeypatch)
    assert _rate(client, headers, _SeasonRef(item["id"], 1), rating=80).status_code == 200


def test_ensure_seasons_synced_only_syncs_when_a_season_is_missing(client, show, monkeypatch):
    item, _ = show
    synced: list = []
    monkeypatch.setattr(tmdb_episodes, "sync_show_episodes", lambda db, title, deadline=None: synced.append(title.id))
    db = SessionLocal()
    try:
        title = db.get(LibraryEntry, item["id"]).title_ref
        tmdb_episodes.ensure_seasons_synced(db, title, {1, 3})  # total_seasons unknown: nothing to sync from
        title.total_seasons = 3
        tmdb_episodes.ensure_seasons_synced(db, None, {1})
        tmdb_episodes.ensure_seasons_synced(db, title, set())
        tmdb_episodes.ensure_seasons_synced(db, title, {1, 2})  # both in the catalog
        # specials and a season past the show's last can't be fetched: asking
        # for them must not start a sync on every call
        tmdb_episodes.ensure_seasons_synced(db, title, {0, 4})
        assert synced == []
        tmdb_episodes.ensure_seasons_synced(db, title, {0, 1, 3})
        assert synced == [title.id]
        title.tmdb_id = None
        tmdb_episodes.ensure_seasons_synced(db, title, {9})
        assert synced == [title.id]
        db.rollback()
    finally:
        db.close()
