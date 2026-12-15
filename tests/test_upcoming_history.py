#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/07/13 09:21:11.000000
Revised: 2026/12/10 20:23:07.885554

Upcoming history: past episodes and film releases, filters, cursors and custom posters.
"""

from datetime import timedelta

from _catalog_helpers import catalog_title_id
from _upcoming_helpers import _add, _png_b64, _season_payload, _set_premium, _set_title_for_entry

from renar_backend.models import utc_today
from renar_backend.tmdb import tmdb_store


def test_history_empty(client, alice):
    _, headers = alice
    assert client.get("/upcoming/history", headers=headers).json() == []


def test_history_lists_past_tv_episode(client, alice, monkeypatch):
    _, headers = alice
    show = _add(
        client,
        headers,
        media_type="tv_show",
        title="Dark",
        title_id=catalog_title_id("tv_show", 70523, "Dark"),
        status="watching",
    )
    aired = utc_today() - timedelta(days=3)
    _set_title_for_entry(client, headers, show["id"], total_seasons=1)

    monkeypatch.setattr(
        tmdb_store,
        "tmdb_get",
        lambda path, params=None: _season_payload((1, "Pilot", aired.isoformat())),
    )
    out = client.get("/upcoming/history", headers=headers).json()
    assert len(out) == 1
    assert out[0]["media_type"] == "tv_show"
    assert out[0]["title_id"] == show["title_id"]
    assert out[0]["date"] == aired.isoformat()
    assert out[0]["days_until"] == -3
    assert (out[0]["season"], out[0]["episode"], out[0]["episode_name"]) == (1, 1, "Pilot")


def test_history_excludes_dropped_show(client, alice, monkeypatch):
    _, headers = alice
    show = _add(
        client,
        headers,
        media_type="tv_show",
        title="Dark",
        title_id=catalog_title_id("tv_show", 70523, "Dark"),
        status="dropped",
    )
    _set_title_for_entry(client, headers, show["id"], total_seasons=1)
    monkeypatch.setattr(
        tmdb_store,
        "tmdb_get",
        lambda path, params=None: _season_payload((1, "Pilot", "2020-01-01")),
    )
    assert client.get("/upcoming/history", headers=headers).json() == []


def test_history_excludes_future_episode(client, alice, monkeypatch):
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
    future = (utc_today() + timedelta(days=5)).isoformat()
    monkeypatch.setattr(tmdb_store, "tmdb_get", lambda path, params=None: _season_payload((1, "Next", future)))
    assert client.get("/upcoming/history", headers=headers).json() == []


def test_history_excludes_episode_airing_today(client, alice, monkeypatch):
    """An episode airing today shows up in /upcoming (as "TODAY"); it must
    not also appear in /upcoming/history, or the same episode is duplicated
    across both lists."""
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
    today = utc_today().isoformat()
    monkeypatch.setattr(
        tmdb_store, "tmdb_get", lambda path, params=None: _season_payload((1, "Today's Episode", today))
    )
    assert client.get("/upcoming/history", headers=headers).json() == []


def test_history_media_type_filter(client, alice, monkeypatch):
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
    film = _add(
        client,
        headers,
        media_type="film",
        title="Heat",
        title_id=catalog_title_id("film", 100, "Heat"),
        status="completed",
    )
    _set_title_for_entry(client, headers, film["id"], release_date=utc_today() - timedelta(days=10))

    tv_out = client.get("/upcoming/history", params={"media_type": "tv_show"}, headers=headers).json()
    assert len(tv_out) == 1
    assert tv_out[0]["media_type"] == "tv_show"

    film_out = client.get("/upcoming/history", params={"media_type": "film"}, headers=headers).json()
    assert len(film_out) == 1
    assert film_out[0]["media_type"] == "film"

    assert len(client.get("/upcoming/history", headers=headers).json()) == 2


def test_history_lists_past_film_release(client, alice):
    _, headers = alice
    film = _add(
        client,
        headers,
        media_type="film",
        title="Heat",
        title_id=catalog_title_id("film", 100, "Heat"),
        status="completed",
    )
    released = utc_today() - timedelta(days=100)
    _set_title_for_entry(client, headers, film["id"], release_date=released)
    out = client.get("/upcoming/history", headers=headers).json()
    assert len(out) == 1
    assert out[0]["media_type"] == "film"
    assert out[0]["title_id"] == film["title_id"]
    assert out[0]["date"] == released.isoformat()
    assert out[0]["days_until"] == -100


def test_history_uses_premium_users_custom_poster(client, alice):
    user, headers = alice
    _set_premium(user["id"])
    film = _add(
        client,
        headers,
        media_type="film",
        title="Heat",
        title_id=catalog_title_id("film", 100, "Heat"),
        status="completed",
    )
    _set_title_for_entry(client, headers, film["id"], release_date=utc_today() - timedelta(days=100))

    r = client.put(f"/media/{film['id']}/poster", json={"image_b64": _png_b64()}, headers=headers)
    assert r.status_code == 200
    custom_poster_url = r.json()["poster_url"]
    assert custom_poster_url.startswith("/images/")

    out = client.get("/upcoming/history", headers=headers).json()
    assert len(out) == 1
    assert out[0]["poster_url"] == custom_poster_url


def test_history_excludes_future_film(client, alice):
    _, headers = alice
    film = _add(
        client,
        headers,
        media_type="film",
        title="Dune Part Three",
        title_id=catalog_title_id("film", 999, "Dune Part Three"),
        status="want_to_watch",
    )
    _set_title_for_entry(client, headers, film["id"], release_date=utc_today() + timedelta(days=30))
    assert client.get("/upcoming/history", headers=headers).json() == []


def test_history_status_filter(client, alice, monkeypatch):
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
    film = _add(
        client,
        headers,
        media_type="film",
        title="Heat",
        title_id=catalog_title_id("film", 100, "Heat"),
        status="completed",
    )
    _set_title_for_entry(client, headers, film["id"], release_date=utc_today() - timedelta(days=10))

    out = client.get("/upcoming/history", params={"status_filter": "completed"}, headers=headers).json()
    assert len(out) == 1
    assert out[0]["media_type"] == "film"


def test_history_pagination_with_before_cursor(client, alice):
    _, headers = alice
    film = _add(
        client,
        headers,
        media_type="film",
        title="Heat",
        title_id=catalog_title_id("film", 100, "Heat"),
        status="completed",
    )
    old = utc_today() - timedelta(days=200)
    _set_title_for_entry(client, headers, film["id"], release_date=old)

    film2 = _add(
        client,
        headers,
        media_type="film",
        title="Old Movie",
        title_id=catalog_title_id("film", 101, "Old Movie"),
        status="completed",
    )
    older = utc_today() - timedelta(days=400)
    _set_title_for_entry(client, headers, film2["id"], release_date=older)

    page1 = client.get("/upcoming/history", params={"limit": 1}, headers=headers).json()
    assert len(page1) == 1
    assert page1[0]["date"] == old.isoformat()

    page2 = client.get("/upcoming/history", params={"limit": 1, "before": page1[0]["date"]}, headers=headers).json()
    assert len(page2) == 1
    assert page2[0]["date"] == older.isoformat()
