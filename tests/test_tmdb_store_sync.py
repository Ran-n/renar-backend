#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 19:56:00.386055
Revised: 2026/12/10 19:56:00.386055

TMDB store: cached answers, episode sync for a show, and the stale fallback when TMDB is down.
"""

from datetime import date

import pytest
from _tmdb_store_helpers import RAW_TV, _make_title, add_show
from fastapi import HTTPException, status

from renar_backend.database import SessionLocal
from renar_backend.models import Episode, Title, TmdbCache, utc_today
from renar_backend.tmdb import tmdb_episodes, tmdb_store


@pytest.fixture
def db():
    session = SessionLocal()
    yield session
    session.close()


# ---------------------------------------------------------------------------
# cached_tmdb: refresh stale details for tracked title (line 252)
# ---------------------------------------------------------------------------


def test_cached_tmdb_refreshes_stale_details_and_syncs_title(client, alice, monkeypatch, db):
    """A stale details cache row must be refreshed when TMDB is reachable, and
    sync_title_details must be called with the new payload (line 252 True branch).

    Sets fetched_at to the distant past so _is_fresh returns False regardless
    of the tmdb_db_cache_hours setting — avoids coupling to site_settings timing.
    """
    import datetime as _dt

    _, headers = alice
    add_show(client, headers, monkeypatch)

    title = db.query(Title).one()

    # Mark the cache row as definitely stale.
    row = db.query(TmdbCache).filter_by(title_id=title.id, kind="details").one()
    row.fetched_at = _dt.datetime(2000, 1, 1, tzinfo=_dt.UTC)
    db.commit()

    updated_payload = {**RAW_TV, "overview": "Updated overview from refresh"}
    monkeypatch.setattr(tmdb_store, "tmdb_get", lambda path, params=None: updated_payload)

    # Call cached_tmdb directly to avoid HTTP-layer site_settings caching issues.
    result = tmdb_store.cached_tmdb(
        db, title.media_type, title.tmdb_id, fetch=tmdb_store.TmdbFetch("details", f"/tv/{title.tmdb_id}")
    )
    assert result["overview"] == "Updated overview from refresh"

    # sync_title_details must have been called (line 252 True branch).
    db.refresh(title)
    assert title.overview == "Updated overview from refresh"


# ---------------------------------------------------------------------------
# sync_episodes
# ---------------------------------------------------------------------------


def test_sync_episodes_inserts_new_rows(db):
    title = _make_title(db)
    data = {
        "episodes": [
            {"episode_number": 1, "name": "Pilot", "air_date": "2020-01-05"},
            {"episode_number": 2, "name": "Second", "air_date": "2020-01-12"},
        ]
    }
    tmdb_episodes.sync_episodes(db, title, 1, data=data)
    db.commit()
    assert db.query(Episode).filter_by(title_id=title.id, season=1).count() == 2


def test_sync_episodes_updates_existing_row(db):
    """Second call with different data must update the existing Episode row."""
    title = _make_title(db)
    data_v1 = {"episodes": [{"episode_number": 1, "name": "Pilot", "air_date": "2020-01-05"}]}
    tmdb_episodes.sync_episodes(db, title, 1, data=data_v1)
    db.commit()

    data_v2 = {"episodes": [{"episode_number": 1, "name": "Pilot (Recut)", "air_date": "2020-01-06"}]}
    tmdb_episodes.sync_episodes(db, title, 1, data=data_v2)
    db.commit()

    row = db.query(Episode).filter_by(title_id=title.id, season=1, episode_number=1).one()
    assert row.name == "Pilot (Recut)"
    assert row.air_date == date(2020, 1, 6)
    # Only one row must exist (update, not duplicate insert).
    assert db.query(Episode).filter_by(title_id=title.id, season=1).count() == 1


def test_sync_episodes_skips_episode_without_episode_number(db):
    """Episodes missing episode_number must be silently skipped (continue branch)."""
    title = _make_title(db)
    data = {"episodes": [{"name": "No number", "air_date": "2020-01-05"}]}
    tmdb_episodes.sync_episodes(db, title, 1, data=data)
    db.commit()
    assert db.query(Episode).count() == 0


# ---------------------------------------------------------------------------
# sync_show_episodes error handling (lines 314-316)
# ---------------------------------------------------------------------------


def test_sync_show_episodes_skips_failed_season_fetch(client, alice, monkeypatch, db):
    """HTTPException from cached_tmdb must be caught per season; the rest of
    the loop must continue and the function must not raise."""
    _, headers = alice
    add_show(client, headers, monkeypatch)  # total_seasons=2 from RAW_TV

    title = db.query(Title).one()

    def _tmdb_down(path, params=None):
        raise HTTPException(status_code=status.HTTP_502_BAD_GATEWAY, detail="TMDB down")

    monkeypatch.setattr(tmdb_store, "tmdb_get", _tmdb_down)
    # Must not raise; both season fetches fail gracefully.
    tmdb_episodes.sync_show_episodes(db, title)
    assert db.query(Episode).count() == 0


def test_sync_show_episodes_skips_show_with_no_total_seasons(db):
    title = _make_title(db)
    title.total_seasons = None
    db.commit()
    # Must return immediately without touching TMDB.
    tmdb_episodes.sync_show_episodes(db, title)
    assert db.query(Episode).count() == 0


def test_sync_show_episodes_skips_already_aired_season(db, monkeypatch):
    """A season whose last known episode has already aired must be skipped
    without a TMDB fetch (line 304 continue branch)."""
    from datetime import timedelta

    title = _make_title(db)
    title.total_seasons = 1
    title.tmdb_id = 1
    db.commit()

    # Pre-insert an episode for season 1 with a past air_date.
    past_date = utc_today() - timedelta(days=10)
    # with a runtime: an aired season without any is asked again every 30 days (item 62)
    db.add(Episode(title_id=title.id, season=1, episode_number=1, air_date=past_date, runtime_minutes=40))
    db.commit()

    called = []
    monkeypatch.setattr(tmdb_store, "tmdb_get", lambda *a, **kw: called.append(a) or {})
    tmdb_episodes.sync_show_episodes(db, title)
    # Season 1 fully aired → must be skipped; no TMDB call expected.
    assert not called


def test_sync_show_episodes_fetches_and_syncs_unairedseason(db, monkeypatch):
    """A season with no episodes yet must be fetched via cached_tmdb and its
    episodes inserted (line 317: sync_episodes called after successful fetch)."""
    title = _make_title(db)
    title.total_seasons = 1
    title.tmdb_id = 1
    db.commit()

    season_payload = {
        "episodes": [
            {"episode_number": 1, "name": "Pilot", "air_date": "2030-01-01"},
        ]
    }
    monkeypatch.setattr(tmdb_store, "tmdb_get", lambda path, params=None: season_payload)
    tmdb_episodes.sync_show_episodes(db, title)

    ep = db.query(Episode).filter_by(title_id=title.id, season=1, episode_number=1).first()
    assert ep is not None
    assert ep.name == "Pilot"


# ---------------------------------------------------------------------------
# cached_tmdb stale fallback: TMDB down, stale row exists (lines 245-246)
# ---------------------------------------------------------------------------


def test_cached_tmdb_stale_fallback_when_tmdb_down(client, alice, monkeypatch, db):
    """When TMDB is down and a stale cache row exists, cached_tmdb must return
    the stale payload (lines 245-246) rather than raising."""
    import datetime as _dt

    _, headers = alice
    add_show(client, headers, monkeypatch)

    title = db.query(Title).one()

    # Mark the cache row as definitely stale.
    row = db.query(TmdbCache).filter_by(title_id=title.id, kind="details").one()
    row.fetched_at = _dt.datetime(2000, 1, 1, tzinfo=_dt.UTC)
    db.commit()

    def _tmdb_down(path, params=None):
        raise HTTPException(status_code=status.HTTP_502_BAD_GATEWAY, detail="TMDB down")

    monkeypatch.setattr(tmdb_store, "tmdb_get", _tmdb_down)

    # Must return the stale payload rather than raising.
    result = tmdb_store.cached_tmdb(
        db, title.media_type, title.tmdb_id, fetch=tmdb_store.TmdbFetch("details", f"/tv/{title.tmdb_id}")
    )
    assert result.get("name") == "The Show"  # stale payload from RAW_TV


def test_warm_title_translations_ignores_a_language_the_app_does_not_have(client, alice, monkeypatch):
    """`lang` is any string a client sends: each one would cache a copy of every title."""
    _, headers = alice
    add_show(client, headers, monkeypatch)
    with SessionLocal() as db:
        title_id = db.query(Title).one().id
        before = db.query(TmdbCache).count()
    monkeypatch.setattr(tmdb_store, "tmdb_get", lambda *a, **kw: pytest.fail("asked TMDB"))

    for language in ("xx", "en", "es-ES", ""):
        tmdb_store.warm_title_translations([title_id], language)

    with SessionLocal() as db:
        assert db.query(TmdbCache).count() == before
