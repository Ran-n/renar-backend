#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 19:55:33.606248
Revised: 2026/12/10 20:06:42.994624

Upcoming history: syncing a show's episodes from the catalog within a time budget.
"""

import time
from datetime import date, timedelta

from _catalog_helpers import catalog_title_id
from _upcoming_helpers import _add, _season_payload, _set_title_for_entry

from renar_backend.database import SessionLocal
from renar_backend.models import Episode, LibraryEntry, utc_today
from renar_backend.routers import upcoming as upcoming_router
from renar_backend.tmdb import tmdb_episodes, tmdb_store


def test_history_second_call_does_not_refetch_fully_aired_season(client, alice, monkeypatch):
    _, headers = alice
    show = _add(
        client,
        headers,
        media_type="tv_show",
        title="Dark",
        title_id=catalog_title_id("tv_show", 70523, "Dark"),
        status="watching",
    )
    _set_title_for_entry(client, headers, show["id"], total_seasons=1)
    aired = (utc_today() - timedelta(days=3)).isoformat()

    calls = {"n": 0}

    def fetch(path, params=None):
        calls["n"] += 1
        return _season_payload((1, "Pilot", aired))

    monkeypatch.setattr(tmdb_store, "tmdb_get", fetch)
    client.get("/upcoming/history", headers=headers)
    assert calls["n"] == 1

    def forbidden(path, params=None):
        raise AssertionError("a fully-aired season must not be refetched")

    monkeypatch.setattr(tmdb_store, "tmdb_get", forbidden)
    out = client.get("/upcoming/history", headers=headers).json()
    assert len(out) == 1


def test_sync_show_episodes_upserts_episode_rows(client, alice, monkeypatch):
    _, headers = alice
    show = _add(
        client,
        headers,
        media_type="tv_show",
        title="Dark",
        title_id=catalog_title_id("tv_show", 70523, "Dark"),
        status="watching",
    )
    _set_title_for_entry(client, headers, show["id"], total_seasons=1)
    monkeypatch.setattr(
        tmdb_store,
        "tmdb_get",
        lambda path, params=None: _season_payload((1, "Pilot", "2020-01-05"), (2, "Secrets", "2020-01-12")),
    )
    client.get("/upcoming/history", headers=headers)

    db = SessionLocal()
    try:
        rows = db.query(Episode).order_by(Episode.episode_number).all()
        assert [(r.season, r.episode_number, r.name) for r in rows] == [
            (1, 1, "Pilot"),
            (1, 2, "Secrets"),
        ]
    finally:
        db.close()


def test_history_rejects_malformed_before_date(client, alice):
    """A malformed `before` cursor must return 422, not a 500 from fromisoformat."""
    _, headers = alice
    r = client.get("/upcoming/history", params={"before": "not-a-date"}, headers=headers)
    assert r.status_code == 422


def test_sync_show_episodes_expired_deadline_skips_tmdb_call(client, alice, monkeypatch):
    """A deadline that's already passed by the time sync_show_episodes runs
    must not start a fresh TMDB round trip — this is what stops one
    slow/retrying show from also delaying every show after it in the same
    /upcoming/history request (see routers/upcoming.py's sync budget)."""
    _, headers = alice
    show = _add(
        client,
        headers,
        media_type="tv_show",
        title="Dark",
        title_id=catalog_title_id("tv_show", 70523, "Dark"),
        status="watching",
    )
    _set_title_for_entry(client, headers, show["id"], total_seasons=2)

    def forbidden(path, params=None):
        raise AssertionError("an already-expired deadline must not start a new TMDB fetch")

    monkeypatch.setattr(tmdb_store, "tmdb_get", forbidden)

    db = SessionLocal()
    try:
        entry = db.get(LibraryEntry, show["id"])
        tmdb_episodes.sync_show_episodes(db, entry.title_ref, deadline=time.monotonic() - 1)
    finally:
        db.close()

    db = SessionLocal()
    try:
        assert db.query(Episode).count() == 0
    finally:
        db.close()


def test_sync_show_episodes_no_deadline_is_unaffected(client, alice, monkeypatch):
    """The periodic background job (notifier.py) calls sync_show_episodes
    with no deadline — that path must keep working exactly as before."""
    _, headers = alice
    show = _add(
        client,
        headers,
        media_type="tv_show",
        title="Dark",
        title_id=catalog_title_id("tv_show", 70523, "Dark"),
        status="watching",
    )
    _set_title_for_entry(client, headers, show["id"], total_seasons=1)
    aired = (utc_today() - timedelta(days=3)).isoformat()
    monkeypatch.setattr(tmdb_store, "tmdb_get", lambda path, params=None: _season_payload((1, "Pilot", aired)))

    db = SessionLocal()
    try:
        entry = db.get(LibraryEntry, show["id"])
        tmdb_episodes.sync_show_episodes(db, entry.title_ref)
    finally:
        db.close()

    db = SessionLocal()
    try:
        assert [(r.season, r.episode_number) for r in db.query(Episode).all()] == [(1, 1)]
    finally:
        db.close()


def test_history_tiny_budget_defers_to_background_then_shows_up_next_call(client, alice, monkeypatch):
    """When the request-path sync budget is already spent, this response
    reflects only whatever was already synced (none, here) — the title's
    episodes are still fetched, just via background_tasks instead of
    inline, so they're already committed by the time of the *next* call.
    Trades "shows up on this exact request" for "this request can never be
    the one that hangs" (see routers/upcoming.py's sync budget)."""
    _, headers = alice
    show = _add(
        client,
        headers,
        media_type="tv_show",
        title="Dark",
        title_id=catalog_title_id("tv_show", 70523, "Dark"),
        status="watching",
    )
    _set_title_for_entry(client, headers, show["id"], total_seasons=1)
    aired = (utc_today() - timedelta(days=3)).isoformat()
    monkeypatch.setattr(tmdb_store, "tmdb_get", lambda path, params=None: _season_payload((1, "Pilot", aired)))
    monkeypatch.setattr(upcoming_router, "_HISTORY_SYNC_BUDGET_S", -1.0)  # already-expired for every title

    first = client.get("/upcoming/history", headers=headers).json()
    assert first == []  # budget already spent — nothing synced in time for this response

    # TestClient runs background tasks to completion before returning the
    # first response, so the episode is already committed by now
    second = client.get("/upcoming/history", headers=headers).json()
    assert len(second) == 1
    assert second[0]["title"] == "Dark"


def _aired(item_id: int, season: int, air_dates: list[date]) -> None:
    with SessionLocal() as db:
        title_id = db.get(LibraryEntry, item_id).title_id
        db.add_all(
            Episode(title_id=title_id, season=season, episode_number=n, air_date=when)
            for n, when in enumerate(air_dates, 1)
        )
        db.commit()


def _page(client, headers, **params) -> list[tuple]:
    out = client.get("/upcoming/history", params=params, headers=headers).json()
    return [(e["date"], e["season"], e["episode"]) for e in out]


def test_history_shows_a_whole_season_released_at_once(client, alice, monkeypatch):
    """Paging continues before the last entry's date, so episodes of that
    day cut off by `limit` were never shown."""
    _, headers = alice
    show = _add(
        client, headers, media_type="tv_show", title="Dark", title_id=catalog_title_id("tv_show", 70523, "Dark")
    )
    monkeypatch.setattr(upcoming_router, "sync_show_episodes", lambda db, title, deadline=None: None)
    drop = utc_today() - timedelta(days=10)
    older = utc_today() - timedelta(days=40)
    _aired(show["id"], 2, [drop] * 5)
    _aired(show["id"], 1, [older] * 3)

    first = _page(client, headers, limit=2)
    assert sorted(first) == [(drop.isoformat(), 2, n) for n in range(1, 6)]
    second = _page(client, headers, limit=2, before=first[-1][0])
    assert sorted(second) == [(older.isoformat(), 1, n) for n in range(1, 4)]
    assert _page(client, headers, limit=2, before=second[-1][0]) == []


def test_history_page_ends_with_the_last_whole_day(client, alice):
    _, headers = alice
    days = [utc_today() - timedelta(days=n) for n in (3, 5, 5, 9)]
    for n, when in enumerate(days):
        film = _add(
            client,
            headers,
            media_type="film",
            title=f"Film {n}",
            title_id=catalog_title_id("film", 100 + n, f"Film {n}"),
            status="completed",
        )
        _set_title_for_entry(client, headers, film["id"], release_date=when)

    assert [e[0] for e in _page(client, headers, limit=1)] == [days[0].isoformat()]
    assert [e[0] for e in _page(client, headers, limit=2)] == [d.isoformat() for d in days[:3]]
    assert [e[0] for e in _page(client, headers, limit=4)] == [d.isoformat() for d in days]
