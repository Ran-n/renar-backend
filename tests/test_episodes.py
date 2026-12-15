#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/07/07 13:25:17.262466
Revised: 2026/12/10 20:23:07.833838

Per-episode tracking: marking one episode or a bulk set watched or unwatched.
"""

from datetime import timedelta

from _catalog_helpers import catalog_title_id
from _episode_helpers import _season_payload, _set_title_for_entry, _show, _watched

from renar_backend.database import SessionLocal
from renar_backend.models import WatchEvent, utc_today
from renar_backend.tmdb import tmdb_store

# ---------- set / unset ----------


def test_set_episode_marks_watched_and_syncs_progress(client, alice):
    _, headers = alice
    show = _show(client, headers)
    r = client.put(f"/media/{show['id']}/episodes/1/2", json={"watched": True}, headers=headers)
    assert r.status_code == 200

    item = client.get(f"/media/{show['id']}", headers=headers).json()
    assert item["episodes_watched"] == 1
    assert (item["current_season"], item["current_episode"]) == (1, 2)
    assert item["status"] == "watching"  # auto-promoted from want_to_watch


def test_unset_episode_removes_watch(client, alice):
    _, headers = alice
    show = _show(client, headers)
    client.put(f"/media/{show['id']}/episodes/1/1", json={"watched": True}, headers=headers)
    client.put(f"/media/{show['id']}/episodes/1/1", json={"watched": False}, headers=headers)
    assert _watched(client, headers, show["id"]) == []


def test_unset_episode_clears_watch_events(client, alice):
    # Unmarking an episode watched must clear its WatchEvent history too, not
    # just the EpisodeWatch cache row — otherwise remarking it watched later
    # creates another WatchEvent on top of the orphaned one(s), and the
    # rewatch/rating history dialog accumulates stale duplicate entries.
    _, headers = alice
    show = _show(client, headers)
    client.put(f"/media/{show['id']}/episodes/1/1", json={"watched": True}, headers=headers)
    client.post(f"/media/{show['id']}/rewatch", json={"season": 1, "episode": 1}, headers=headers)
    client.put(f"/media/{show['id']}/episodes/1/1", json={"watched": False}, headers=headers)

    db = SessionLocal()
    try:
        remaining = (
            db.query(WatchEvent)
            .filter(WatchEvent.media_item_id == show["id"], WatchEvent.season == 1, WatchEvent.episode == 1)
            .count()
        )
        assert remaining == 0
    finally:
        db.close()

    # Remarking watched afterward starts a fresh single-entry history, not a
    # third event stacked on the two orphaned ones.
    client.put(f"/media/{show['id']}/episodes/1/1", json={"watched": True}, headers=headers)
    events = client.get(f"/media/{show['id']}/rewatch-events?season=1&episode=1", headers=headers).json()
    assert len(events) == 1


def test_bulk_unmark_clears_watch_events(client, alice):
    _, headers = alice
    show = _show(client, headers)
    client.put(f"/media/{show['id']}/episodes/1/1", json={"watched": True}, headers=headers)
    client.post(
        f"/media/{show['id']}/episodes/bulk",
        json={"season": 1, "episodes": [1], "watched": False},
        headers=headers,
    )

    db = SessionLocal()
    try:
        remaining = (
            db.query(WatchEvent)
            .filter(WatchEvent.media_item_id == show["id"], WatchEvent.season == 1, WatchEvent.episode == 1)
            .count()
        )
        assert remaining == 0
    finally:
        db.close()


def test_set_episode_with_rating(client, alice):
    _, headers = alice
    show = _show(client, headers)
    client.put(
        f"/media/{show['id']}/episodes/1/1",
        json={"watched": True, "rating": 9},
        headers=headers,
    )
    body = client.get(f"/media/{show['id']}/episodes", headers=headers).json()
    assert body["watched"][0]["rating"] == 9
    assert body["episode_avg"] == 9.0


def test_set_episode_invalid_rating_rejected(client, alice):
    _, headers = alice
    show = _show(client, headers)
    r = client.put(
        f"/media/{show['id']}/episodes/1/1",
        json={"watched": True, "rating": 0},
        headers=headers,
    )
    assert r.status_code == 422


def test_set_episode_on_other_users_show_not_found(client, alice, bob):
    _, alice_headers = alice
    _, bob_headers = bob
    show = _show(client, alice_headers)
    r = client.put(f"/media/{show['id']}/episodes/1/1", json={"watched": True}, headers=bob_headers)
    assert r.status_code == 404


def test_set_episode_future_air_date_rejected(client, alice, monkeypatch):
    _, headers = alice
    show = _show(client, headers, media_type="tv_show", title_id=catalog_title_id("tv_show", 70523, "Dark"))
    _set_title_for_entry(client, headers, show["id"], total_seasons=1)
    future = utc_today() + timedelta(days=10)
    monkeypatch.setattr(
        tmdb_store,
        "tmdb_get",
        lambda path, params=None: _season_payload(
            (1, "Future Ep", future.isoformat()),
        ),
    )
    assert client.get("/upcoming/history", headers=headers).status_code == 200  # seeds Episode catalog

    r = client.put(f"/media/{show['id']}/episodes/1/1", json={"watched": True}, headers=headers)
    assert r.status_code == 422
    assert "not aired" in r.json()["detail"].lower()


def test_set_episode_past_air_date_allowed(client, alice, monkeypatch):
    _, headers = alice
    show = _show(client, headers, media_type="tv_show", title_id=catalog_title_id("tv_show", 70523, "Dark"))
    _set_title_for_entry(client, headers, show["id"], total_seasons=1)
    past = utc_today() - timedelta(days=3)
    monkeypatch.setattr(
        tmdb_store,
        "tmdb_get",
        lambda path, params=None: _season_payload(
            (1, "Aired Ep", past.isoformat()),
        ),
    )
    assert client.get("/upcoming/history", headers=headers).status_code == 200

    r = client.put(f"/media/{show['id']}/episodes/1/1", json={"watched": True}, headers=headers)
    assert r.status_code == 200


def test_set_episode_no_catalog_row_allowed(client, alice):
    """Episode not in our catalog (no catalog title / no Episode row) → no guard."""
    _, headers = alice
    show = _show(client, headers)  # no catalog title
    r = client.put(f"/media/{show['id']}/episodes/1/1", json={"watched": True}, headers=headers)
    assert r.status_code == 200


def test_set_episode_null_air_date_allowed(client, alice, monkeypatch):
    """Episode in catalog but air_date is NULL → no guard (treat as possibly aired)."""
    _, headers = alice
    show = _show(client, headers, media_type="tv_show", title_id=catalog_title_id("tv_show", 70523, "Dark"))
    _set_title_for_entry(client, headers, show["id"], total_seasons=1)
    monkeypatch.setattr(
        tmdb_store,
        "tmdb_get",
        lambda path, params=None: _season_payload(
            (1, "Unknown Date", None),
        ),
    )
    assert client.get("/upcoming/history", headers=headers).status_code == 200

    r = client.put(f"/media/{show['id']}/episodes/1/1", json={"watched": True}, headers=headers)
    assert r.status_code == 200


def test_bulk_episodes_future_air_date_rejected(client, alice, monkeypatch):
    _, headers = alice
    show = _show(
        client, headers, media_type="tv_show", title_id=catalog_title_id("tv_show", 70523, "Dark"), total_episodes=3
    )
    _set_title_for_entry(client, headers, show["id"], total_seasons=1)
    past = utc_today() - timedelta(days=3)
    future = utc_today() + timedelta(days=10)
    monkeypatch.setattr(
        tmdb_store,
        "tmdb_get",
        lambda path, params=None: _season_payload(
            (1, "Aired", past.isoformat()),
            (2, "Future", future.isoformat()),
        ),
    )
    assert client.get("/upcoming/history", headers=headers).status_code == 200

    r = client.post(
        f"/media/{show['id']}/episodes/bulk",
        json={"season": 1, "episodes": [1, 2]},
        headers=headers,
    )
    assert r.status_code == 422
    assert "not aired" in r.json()["detail"].lower()

    # Only the aired episode (ep 1) can be marked
    r = client.post(
        f"/media/{show['id']}/episodes/bulk",
        json={"season": 1, "episodes": [1]},
        headers=headers,
    )
    assert r.status_code == 200


def test_watching_all_episodes_completes_show(client, alice):
    _, headers = alice
    show = _show(client, headers, total_episodes=2)
    client.put(f"/media/{show['id']}/episodes/1/1", json={"watched": True}, headers=headers)
    client.put(f"/media/{show['id']}/episodes/1/2", json={"watched": True}, headers=headers)
    item = client.get(f"/media/{show['id']}", headers=headers).json()
    assert item["status"] == "completed"


def test_unwatching_an_episode_reverts_completed_to_watching(client, alice):
    _, headers = alice
    show = _show(client, headers, total_episodes=2)
    client.put(f"/media/{show['id']}/episodes/1/1", json={"watched": True}, headers=headers)
    client.put(f"/media/{show['id']}/episodes/1/2", json={"watched": True}, headers=headers)
    assert client.get(f"/media/{show['id']}", headers=headers).json()["status"] == "completed"

    client.put(f"/media/{show['id']}/episodes/1/2", json={"watched": False}, headers=headers)
    item = client.get(f"/media/{show['id']}", headers=headers).json()
    assert item["status"] == "watching"
    assert item["episodes_watched"] == 1


def test_unwatching_last_episode_reverts_completed_to_want_to_watch(client, alice):
    _, headers = alice
    show = _show(client, headers, total_episodes=1)
    client.put(f"/media/{show['id']}/episodes/1/1", json={"watched": True}, headers=headers)
    assert client.get(f"/media/{show['id']}", headers=headers).json()["status"] == "completed"

    client.put(f"/media/{show['id']}/episodes/1/1", json={"watched": False}, headers=headers)
    item = client.get(f"/media/{show['id']}", headers=headers).json()
    assert item["status"] == "want_to_watch"
    assert item["episodes_watched"] == 0


# ---------- bulk ----------


def test_bulk_mark_creates_watch_events(client, alice):
    # Bulk-marking (e.g. "mark whole season watched") must create the same
    # initial WatchEvent as the single-episode toggle does — otherwise these
    # episodes show as watched but have empty rewatch/rating history forever.
    _, headers = alice
    show = _show(client, headers, total_episodes=10)
    client.post(
        f"/media/{show['id']}/episodes/bulk",
        json={"season": 1, "episodes": [1, 2]},
        headers=headers,
    )
    events = client.get(f"/media/{show['id']}/rewatch-events?season=1&episode=1", headers=headers).json()
    assert len(events) == 1
    assert events[0]["is_initial"] is True


def test_bulk_mark_and_unmark(client, alice):
    _, headers = alice
    show = _show(client, headers, total_episodes=10)
    r = client.post(
        f"/media/{show['id']}/episodes/bulk",
        json={"season": 1, "episodes": [1, 2, 3]},
        headers=headers,
    )
    assert r.status_code == 200
    assert _watched(client, headers, show["id"]) == [(1, 1), (1, 2), (1, 3)]

    client.post(
        f"/media/{show['id']}/episodes/bulk",
        json={"season": 1, "episodes": [2, 3], "watched": False},
        headers=headers,
    )
    assert _watched(client, headers, show["id"]) == [(1, 1)]


def test_bulk_empty_episode_list_rejected(client, alice):
    _, headers = alice
    show = _show(client, headers)
    r = client.post(
        f"/media/{show['id']}/episodes/bulk",
        json={"season": 1, "episodes": []},
        headers=headers,
    )
    assert r.status_code == 422
