#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/07/13 09:21:11.000000
Revised: 2026/11/25 09:46:49.857425

/upcoming/history: past aired episodes and released films for tracked
titles. Episode data is backfilled lazily (through the same TMDB season
cache season_tmdb() uses) on the first request that needs it.
"""

import base64
import io
import time
from datetime import date, timedelta

from PIL import Image as PILImage

from renar_backend.database import SessionLocal
from renar_backend.models import Episode, LibraryEntry, User, utcnow
from renar_backend.routers import upcoming as upcoming_router
from renar_backend.tmdb import tmdb_store


def _set_premium(user_id: int, days: int = 30) -> None:
    db = SessionLocal()
    try:
        db.get(User, user_id).premium_until = utcnow() + timedelta(days=days)
        db.commit()
    finally:
        db.close()


def _png_b64() -> str:
    img = PILImage.new("RGB", (20, 30), (200, 30, 30))
    out = io.BytesIO()
    img.save(out, format="PNG")
    return base64.b64encode(out.getvalue()).decode()


def _add(client, headers, **kwargs) -> dict:
    payload = {"title": "Placeholder", "status": "watching"} | kwargs
    r = client.post("/media", json=payload, headers=headers)
    assert r.status_code == 201, r.text
    return r.json()


def _set_title_for_entry(client, headers, item_id: int, **fields) -> None:
    db = SessionLocal()
    try:
        entry = db.get(LibraryEntry, item_id)
        for k, v in fields.items():
            setattr(entry.title_ref, k, v)
        db.commit()
    finally:
        db.close()


def _season_payload(*episodes: tuple[int, str, str]) -> dict:
    return {"episodes": [{"episode_number": n, "name": name, "air_date": air_date} for n, name, air_date in episodes]}


def test_history_empty(client, alice):
    _, headers = alice
    assert client.get("/upcoming/history", headers=headers).json() == []


def test_history_lists_past_tv_episode(client, alice, monkeypatch):
    _, headers = alice
    show = _add(client, headers, media_type="tv_show", title="Dark", tmdb_id=70523, status="watching")
    aired = date.today() - timedelta(days=3)
    _set_title_for_entry(client, headers, show["id"], total_seasons=1)

    monkeypatch.setattr(
        tmdb_store,
        "tmdb_get",
        lambda path, params=None, cache=True: _season_payload((1, "Pilot", aired.isoformat())),
    )
    out = client.get("/upcoming/history", headers=headers).json()
    assert len(out) == 1
    assert out[0]["media_type"] == "tv_show"
    assert out[0]["date"] == aired.isoformat()
    assert out[0]["days_until"] == -3
    assert (out[0]["season"], out[0]["episode"], out[0]["episode_name"]) == (1, 1, "Pilot")


def test_history_excludes_dropped_show(client, alice, monkeypatch):
    _, headers = alice
    show = _add(client, headers, media_type="tv_show", title="Dark", tmdb_id=70523, status="dropped")
    _set_title_for_entry(client, headers, show["id"], total_seasons=1)
    monkeypatch.setattr(
        tmdb_store,
        "tmdb_get",
        lambda path, params=None, cache=True: _season_payload((1, "Pilot", "2020-01-01")),
    )
    assert client.get("/upcoming/history", headers=headers).json() == []


def test_history_excludes_future_episode(client, alice, monkeypatch):
    _, headers = alice
    show = _add(client, headers, media_type="tv_show", title="Dark", tmdb_id=70523, status="watching")
    _set_title_for_entry(client, headers, show["id"], total_seasons=1)
    future = (date.today() + timedelta(days=5)).isoformat()
    monkeypatch.setattr(
        tmdb_store, "tmdb_get", lambda path, params=None, cache=True: _season_payload((1, "Next", future))
    )
    assert client.get("/upcoming/history", headers=headers).json() == []


def test_history_excludes_episode_airing_today(client, alice, monkeypatch):
    """An episode airing today shows up in /upcoming (as "TODAY"); it must
    not also appear in /upcoming/history, or the same episode is duplicated
    across both lists."""
    _, headers = alice
    show = _add(client, headers, media_type="tv_show", title="Dark", tmdb_id=70523, status="watching")
    _set_title_for_entry(client, headers, show["id"], total_seasons=1)
    today = date.today().isoformat()
    monkeypatch.setattr(
        tmdb_store, "tmdb_get", lambda path, params=None, cache=True: _season_payload((1, "Today's Episode", today))
    )
    assert client.get("/upcoming/history", headers=headers).json() == []


def test_history_media_type_filter(client, alice, monkeypatch):
    _, headers = alice
    show = _add(client, headers, media_type="tv_show", title="Dark", tmdb_id=70523, status="watching")
    _set_title_for_entry(client, headers, show["id"], total_seasons=1)
    aired = (date.today() - timedelta(days=3)).isoformat()
    monkeypatch.setattr(
        tmdb_store, "tmdb_get", lambda path, params=None, cache=True: _season_payload((1, "Pilot", aired))
    )
    film = _add(client, headers, media_type="film", title="Heat", tmdb_id=100, status="completed")
    _set_title_for_entry(client, headers, film["id"], release_date=date.today() - timedelta(days=10))

    tv_out = client.get("/upcoming/history", params={"media_type": "tv_show"}, headers=headers).json()
    assert len(tv_out) == 1
    assert tv_out[0]["media_type"] == "tv_show"

    film_out = client.get("/upcoming/history", params={"media_type": "film"}, headers=headers).json()
    assert len(film_out) == 1
    assert film_out[0]["media_type"] == "film"

    assert len(client.get("/upcoming/history", headers=headers).json()) == 2


def test_history_lists_past_film_release(client, alice):
    _, headers = alice
    film = _add(client, headers, media_type="film", title="Heat", tmdb_id=100, status="completed")
    released = date.today() - timedelta(days=100)
    _set_title_for_entry(client, headers, film["id"], release_date=released)
    out = client.get("/upcoming/history", headers=headers).json()
    assert len(out) == 1
    assert out[0]["media_type"] == "film"
    assert out[0]["date"] == released.isoformat()
    assert out[0]["days_until"] == -100


def test_history_uses_premium_users_custom_poster(client, alice):
    user, headers = alice
    _set_premium(user["id"])
    film = _add(client, headers, media_type="film", title="Heat", tmdb_id=100, status="completed")
    _set_title_for_entry(client, headers, film["id"], release_date=date.today() - timedelta(days=100))

    r = client.put(f"/media/{film['id']}/poster", json={"image_b64": _png_b64()}, headers=headers)
    assert r.status_code == 200
    custom_poster_url = r.json()["poster_url"]
    assert custom_poster_url.startswith("/images/")

    out = client.get("/upcoming/history", headers=headers).json()
    assert len(out) == 1
    assert out[0]["poster_url"] == custom_poster_url


def test_history_excludes_future_film(client, alice):
    _, headers = alice
    film = _add(client, headers, media_type="film", title="Dune Part Three", tmdb_id=999, status="want_to_watch")
    _set_title_for_entry(client, headers, film["id"], release_date=date.today() + timedelta(days=30))
    assert client.get("/upcoming/history", headers=headers).json() == []


def test_history_status_filter(client, alice, monkeypatch):
    _, headers = alice
    show = _add(client, headers, media_type="tv_show", title="Dark", tmdb_id=70523, status="watching")
    _set_title_for_entry(client, headers, show["id"], total_seasons=1)
    aired = (date.today() - timedelta(days=3)).isoformat()
    monkeypatch.setattr(
        tmdb_store, "tmdb_get", lambda path, params=None, cache=True: _season_payload((1, "Pilot", aired))
    )
    film = _add(client, headers, media_type="film", title="Heat", tmdb_id=100, status="completed")
    _set_title_for_entry(client, headers, film["id"], release_date=date.today() - timedelta(days=10))

    out = client.get("/upcoming/history", params={"status_filter": "completed"}, headers=headers).json()
    assert len(out) == 1
    assert out[0]["media_type"] == "film"


def test_history_pagination_with_before_cursor(client, alice):
    _, headers = alice
    film = _add(client, headers, media_type="film", title="Heat", tmdb_id=100, status="completed")
    old = date.today() - timedelta(days=200)
    _set_title_for_entry(client, headers, film["id"], release_date=old)

    film2 = _add(client, headers, media_type="film", title="Old Movie", tmdb_id=101, status="completed")
    older = date.today() - timedelta(days=400)
    _set_title_for_entry(client, headers, film2["id"], release_date=older)

    page1 = client.get("/upcoming/history", params={"limit": 1}, headers=headers).json()
    assert len(page1) == 1
    assert page1[0]["date"] == old.isoformat()

    page2 = client.get("/upcoming/history", params={"limit": 1, "before": page1[0]["date"]}, headers=headers).json()
    assert len(page2) == 1
    assert page2[0]["date"] == older.isoformat()


def test_history_second_call_does_not_refetch_fully_aired_season(client, alice, monkeypatch):
    _, headers = alice
    show = _add(client, headers, media_type="tv_show", title="Dark", tmdb_id=70523, status="watching")
    _set_title_for_entry(client, headers, show["id"], total_seasons=1)
    aired = (date.today() - timedelta(days=3)).isoformat()

    calls = {"n": 0}

    def fetch(path, params=None, cache=True):
        calls["n"] += 1
        return _season_payload((1, "Pilot", aired))

    monkeypatch.setattr(tmdb_store, "tmdb_get", fetch)
    client.get("/upcoming/history", headers=headers)
    assert calls["n"] == 1

    def forbidden(path, params=None, cache=True):
        raise AssertionError("a fully-aired season must not be refetched")

    monkeypatch.setattr(tmdb_store, "tmdb_get", forbidden)
    out = client.get("/upcoming/history", headers=headers).json()
    assert len(out) == 1


def test_sync_show_episodes_upserts_episode_rows(client, alice, monkeypatch):
    _, headers = alice
    show = _add(client, headers, media_type="tv_show", title="Dark", tmdb_id=70523, status="watching")
    _set_title_for_entry(client, headers, show["id"], total_seasons=1)
    monkeypatch.setattr(
        tmdb_store,
        "tmdb_get",
        lambda path, params=None, cache=True: _season_payload((1, "Pilot", "2020-01-05"), (2, "Secrets", "2020-01-12")),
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
    show = _add(client, headers, media_type="tv_show", title="Dark", tmdb_id=70523, status="watching")
    _set_title_for_entry(client, headers, show["id"], total_seasons=2)

    def forbidden(path, params=None, cache=True):
        raise AssertionError("an already-expired deadline must not start a new TMDB fetch")

    monkeypatch.setattr(tmdb_store, "tmdb_get", forbidden)

    db = SessionLocal()
    try:
        entry = db.get(LibraryEntry, show["id"])
        tmdb_store.sync_show_episodes(db, entry.title_ref, deadline=time.monotonic() - 1)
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
    show = _add(client, headers, media_type="tv_show", title="Dark", tmdb_id=70523, status="watching")
    _set_title_for_entry(client, headers, show["id"], total_seasons=1)
    aired = (date.today() - timedelta(days=3)).isoformat()
    monkeypatch.setattr(
        tmdb_store, "tmdb_get", lambda path, params=None, cache=True: _season_payload((1, "Pilot", aired))
    )

    db = SessionLocal()
    try:
        entry = db.get(LibraryEntry, show["id"])
        tmdb_store.sync_show_episodes(db, entry.title_ref)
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
    show = _add(client, headers, media_type="tv_show", title="Dark", tmdb_id=70523, status="watching")
    _set_title_for_entry(client, headers, show["id"], total_seasons=1)
    aired = (date.today() - timedelta(days=3)).isoformat()
    monkeypatch.setattr(
        tmdb_store, "tmdb_get", lambda path, params=None, cache=True: _season_payload((1, "Pilot", aired))
    )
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
    show = _add(client, headers, media_type="tv_show", title="Dark", tmdb_id=70523)
    monkeypatch.setattr(upcoming_router, "sync_show_episodes", lambda db, title, deadline=None: None)
    drop = date.today() - timedelta(days=10)
    older = date.today() - timedelta(days=40)
    _aired(show["id"], 2, [drop] * 5)
    _aired(show["id"], 1, [older] * 3)

    first = _page(client, headers, limit=2)
    assert sorted(first) == [(drop.isoformat(), 2, n) for n in range(1, 6)]
    second = _page(client, headers, limit=2, before=first[-1][0])
    assert sorted(second) == [(older.isoformat(), 1, n) for n in range(1, 4)]
    assert _page(client, headers, limit=2, before=second[-1][0]) == []


def test_history_page_ends_with_the_last_whole_day(client, alice):
    _, headers = alice
    days = [date.today() - timedelta(days=n) for n in (3, 5, 5, 9)]
    for n, when in enumerate(days):
        film = _add(client, headers, media_type="film", title=f"Film {n}", tmdb_id=100 + n, status="completed")
        _set_title_for_entry(client, headers, film["id"], release_date=when)

    assert [e[0] for e in _page(client, headers, limit=1)] == [days[0].isoformat()]
    assert [e[0] for e in _page(client, headers, limit=2)] == [d.isoformat() for d in days[:3]]
    assert [e[0] for e in _page(client, headers, limit=4)] == [d.isoformat() for d in days]
