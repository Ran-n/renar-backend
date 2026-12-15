#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 19:48:31.507354
Revised: 2026/12/10 19:55:06.830752

Completing a show backfills its aired episodes, and catching up on an airing show.
"""

from datetime import timedelta

from _catalog_helpers import catalog_title_id
from _episode_helpers import _season_payload, _set_title_for_entry, _show, _watched

from renar_backend.database import SessionLocal
from renar_backend.models import LibraryEntry, WatchStatus, utc_today
from renar_backend.tmdb import tmdb_store

# ---------- status -> completed backfills aired episodes ----------


def test_status_completed_marks_only_aired_episodes_watched(client, alice, monkeypatch):
    _, headers = alice
    show = _show(client, headers, media_type="tv_show", title_id=catalog_title_id("tv_show", 70523, "Dark"))
    _set_title_for_entry(client, headers, show["id"], total_seasons=1)
    aired = utc_today() - timedelta(days=3)
    unaired = utc_today() + timedelta(days=10)
    monkeypatch.setattr(
        tmdb_store,
        "tmdb_get",
        lambda path, params=None: _season_payload(
            (1, "Pilot", aired.isoformat()),
            (2, "Second", aired.isoformat()),
            (3, "Unaired", unaired.isoformat()),
        ),
    )

    r = client.patch(f"/media/{show['id']}", json={"status": "completed"}, headers=headers)
    assert r.status_code == 200
    assert r.json()["status"] == "completed"
    assert r.json()["episodes_watched"] == 2
    assert _watched(client, headers, show["id"]) == [(1, 1), (1, 2)]


def test_status_completed_backfill_creates_watch_events(client, alice, monkeypatch):
    # Same rule as the bulk-mark endpoint: episodes backfilled by setting
    # status straight to "completed" must get an initial WatchEvent too, not
    # just an EpisodeWatch row — otherwise their rating/rewatch history is
    # silently empty despite showing as watched.
    _, headers = alice
    show = _show(client, headers, media_type="tv_show", title_id=catalog_title_id("tv_show", 70523, "Dark"))
    _set_title_for_entry(client, headers, show["id"], total_seasons=1)
    aired = utc_today() - timedelta(days=3)
    monkeypatch.setattr(
        tmdb_store,
        "tmdb_get",
        lambda path, params=None: _season_payload((1, "Pilot", aired.isoformat())),
    )

    client.patch(f"/media/{show['id']}", json={"status": "completed"}, headers=headers)
    events = client.get(f"/media/{show['id']}/rewatch-events?season=1&episode=1", headers=headers).json()
    assert len(events) == 1
    assert events[0]["is_initial"] is True


def test_status_completed_with_explicit_episodes_watched_skips_auto_mark(client, alice, monkeypatch):
    _, headers = alice
    show = _show(client, headers, media_type="tv_show", title_id=catalog_title_id("tv_show", 70523, "Dark"))
    _set_title_for_entry(client, headers, show["id"], total_seasons=1)
    aired = utc_today() - timedelta(days=3)
    monkeypatch.setattr(
        tmdb_store,
        "tmdb_get",
        lambda path, params=None: _season_payload((1, "Pilot", aired.isoformat())),
    )

    r = client.patch(f"/media/{show['id']}", json={"status": "completed", "episodes_watched": 5}, headers=headers)
    assert r.status_code == 200
    assert r.json()["episodes_watched"] == 5
    assert _watched(client, headers, show["id"]) == []


def test_status_completed_without_catalog_title_is_noop(client, alice):
    _, headers = alice
    show = _show(client, headers, media_type="tv_show")

    r = client.patch(f"/media/{show['id']}", json={"status": "completed"}, headers=headers)
    assert r.status_code == 200
    assert r.json()["episodes_watched"] == 0
    assert _watched(client, headers, show["id"]) == []


def test_status_completed_does_not_remark_already_watched_episodes(client, alice, monkeypatch):
    _, headers = alice
    show = _show(client, headers, media_type="tv_show", title_id=catalog_title_id("tv_show", 70523, "Dark"))
    _set_title_for_entry(client, headers, show["id"], total_seasons=1)
    aired = utc_today() - timedelta(days=3)
    monkeypatch.setattr(
        tmdb_store,
        "tmdb_get",
        lambda path, params=None: _season_payload((1, "Pilot", aired.isoformat()), (2, "Two", aired.isoformat())),
    )
    client.put(f"/media/{show['id']}/episodes/1/1", json={"watched": True, "rating": 7}, headers=headers)

    r = client.patch(f"/media/{show['id']}", json={"status": "completed"}, headers=headers)
    assert r.status_code == 200
    body = client.get(f"/media/{show['id']}/episodes", headers=headers).json()
    watched_by_ep = {(w["season"], w["episode"]): w["rating"] for w in body["watched"]}
    assert watched_by_ep == {(1, 1): 7, (1, 2): None}


# ---------- catching up: airing shows stay in progress, ended ones complete ----------


def _two_aired_one_upcoming(client, headers, monkeypatch, *, show_status):
    # Title.total_episodes (3) reflects TMDB's flat number_of_episodes, which
    # already counts episode 3 even though it hasn't aired yet — the aired-only
    # Episode catalog count (2) is the real "caught up" threshold.
    show = _show(
        client, headers, media_type="tv_show", title_id=catalog_title_id("tv_show", 70523, "Dark"), total_episodes=3
    )
    _set_title_for_entry(client, headers, show["id"], total_seasons=1, show_status=show_status)
    aired = utc_today() - timedelta(days=3)
    unaired = utc_today() + timedelta(days=10)
    monkeypatch.setattr(
        tmdb_store,
        "tmdb_get",
        lambda path, params=None: _season_payload(
            (1, "Ep1", aired.isoformat()), (2, "Ep2", aired.isoformat()), (3, "Ep3", unaired.isoformat())
        ),
    )
    # seeds the Episode catalog the same way /upcoming/history does — the
    # per-episode toggle endpoint itself does NOT sync it
    assert client.get("/upcoming/history", headers=headers).status_code == 200
    client.put(f"/media/{show['id']}/episodes/1/1", json={"watched": True}, headers=headers)
    client.put(f"/media/{show['id']}/episodes/1/2", json={"watched": True}, headers=headers)
    return show


def test_caught_up_on_airing_show_stays_watching(client, alice, monkeypatch):
    _, headers = alice
    show = _two_aired_one_upcoming(client, headers, monkeypatch, show_status="Returning Series")
    item = client.get(f"/media/{show['id']}", headers=headers).json()
    assert item["episodes_watched"] == 2
    assert item["status"] == "watching"


def test_caught_up_on_ended_show_completes(client, alice, monkeypatch):
    _, headers = alice
    show = _two_aired_one_upcoming(client, headers, monkeypatch, show_status="Ended")
    assert client.get(f"/media/{show['id']}", headers=headers).json()["status"] == "completed"


def test_caught_up_on_show_with_unknown_status_completes(client, alice, monkeypatch):
    # no TMDB production status (unmatched / never fetched): nothing says it's
    # still airing, so completion works as before
    _, headers = alice
    show = _two_aired_one_upcoming(client, headers, monkeypatch, show_status=None)
    assert client.get(f"/media/{show['id']}", headers=headers).json()["status"] == "completed"


def test_setting_airing_show_completed_marks_aired_and_stays_watching(client, alice, monkeypatch):
    _, headers = alice
    show = _show(
        client, headers, media_type="tv_show", title_id=catalog_title_id("tv_show", 70523, "Dark"), total_episodes=2
    )
    _set_title_for_entry(client, headers, show["id"], total_seasons=1, show_status="Returning Series")
    aired = utc_today() - timedelta(days=3)
    monkeypatch.setattr(
        tmdb_store,
        "tmdb_get",
        lambda path, params=None: _season_payload((1, "Ep1", aired.isoformat()), (2, "Ep2", aired.isoformat())),
    )
    r = client.patch(f"/media/{show['id']}", json={"status": "completed"}, headers=headers)
    assert r.status_code == 200
    assert r.json()["status"] == "watching"
    assert r.json()["episodes_watched"] == 2


def test_show_ending_completes_caught_up_entries_and_revival_reopens_them(client, alice, monkeypatch):
    _, headers = alice
    show = _two_aired_one_upcoming(client, headers, monkeypatch, show_status="Returning Series")
    db = SessionLocal()
    try:
        title = db.get(LibraryEntry, show["id"]).title_ref
        tmdb_store.sync_title_details(db, title, {"status": "Ended"})
        db.commit()
        assert db.get(LibraryEntry, show["id"]).status == WatchStatus.completed
        tmdb_store.sync_title_details(db, title, {"status": "Returning Series"})
        db.commit()
        assert db.get(LibraryEntry, show["id"]).status == WatchStatus.watching
    finally:
        db.close()


def test_show_ending_leaves_behind_entries_alone(client, alice, monkeypatch):
    _, headers = alice
    show = _show(
        client, headers, media_type="tv_show", title_id=catalog_title_id("tv_show", 70523, "Dark"), total_episodes=3
    )
    _set_title_for_entry(client, headers, show["id"], total_seasons=1, show_status="Returning Series")
    client.put(f"/media/{show['id']}/episodes/1/1", json={"watched": True}, headers=headers)
    db = SessionLocal()
    try:
        title = db.get(LibraryEntry, show["id"]).title_ref
        tmdb_store.sync_title_details(db, title, {"status": "Ended"})
        db.commit()
        assert db.get(LibraryEntry, show["id"]).status == WatchStatus.watching
    finally:
        db.close()
