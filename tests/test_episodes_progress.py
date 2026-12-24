#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 19:48:31.748143
Revised: 2026/12/24 20:21:41.599365

Films and specials, progress and rewatches, and writes that race each other.
"""

import threading
from concurrent.futures import ThreadPoolExecutor
from datetime import timedelta

from _catalog_helpers import catalog_title_id
from _episode_helpers import _entry, _show, _watched
from _events_helpers import InlineLoop
from _waits import PATIENCE_S

from renar_backend import events
from renar_backend.catalog.progress import aired_episode_total, regular_episode_count
from renar_backend.database import SessionLocal
from renar_backend.models import Episode, EpisodeWatch, LibraryEntry, Title, WatchStatus, utc_today
from renar_backend.routers import media


def test_a_film_has_no_episodes_to_mark(client, alice):
    _, headers = alice
    film = client.post("/media", json={"media_type": "film", "title": "Heat"}, headers=headers).json()
    url = f"/media/{film['id']}/episodes"
    assert client.put(f"{url}/1/1", json={"watched": True}, headers=headers).status_code == 422
    bulk = {"season": 1, "episodes": [1], "watched": True}
    assert client.post(f"{url}/bulk", json=bulk, headers=headers).status_code == 422
    assert _watched(client, headers, film["id"]) == []
    assert _entry(client, headers, film["id"])["status"] == "want_to_watch"


def test_episode_rows_a_film_already_has_can_be_unmarked(client, alice):
    _, headers = alice
    film = client.post("/media", json={"media_type": "film", "title": "Heat"}, headers=headers).json()
    with SessionLocal() as db:
        db.add_all(EpisodeWatch(media_item_id=film["id"], season=1, episode=n) for n in (1, 2))
        db.commit()
    url = f"/media/{film['id']}/episodes"
    assert client.put(f"{url}/1/1", json={"watched": False}, headers=headers).status_code == 200
    bulk = {"season": 1, "episodes": [2], "watched": False}
    assert client.post(f"{url}/bulk", json=bulk, headers=headers).status_code == 200
    assert _watched(client, headers, film["id"]) == []


def test_negative_season_and_episode_rejected(client, alice):
    _, headers = alice
    show = _show(client, headers)
    url = f"/media/{show['id']}/episodes"
    for where in ("-1/1", "1/-1", "2147483648/1", "1/2147483648"):
        assert client.put(f"{url}/{where}", json={"watched": True}, headers=headers).status_code == 422
    bulk = {"season": 1, "episodes": [1, -2], "watched": True}
    assert client.post(f"{url}/bulk", json=bulk, headers=headers).status_code == 422
    assert _watched(client, headers, show["id"]) == []


def test_specials_do_not_finish_a_show(client, alice):
    """Three episodes, one regular and two specials watched: not the whole show."""
    _, headers = alice
    show = _show(client, headers)  # total_episodes=3
    url = f"/media/{show['id']}/episodes"
    client.post(f"{url}/bulk", json={"season": 0, "episodes": [1, 2], "watched": True}, headers=headers)
    client.put(f"{url}/1/1", json={"watched": True}, headers=headers)
    item = _entry(client, headers, show["id"])
    assert (item["status"], item["episodes_watched"]) == ("watching", 3)

    client.post(f"{url}/bulk", json={"season": 1, "episodes": [2, 3], "watched": True}, headers=headers)
    assert _entry(client, headers, show["id"])["status"] == "completed"


def test_aired_total_leaves_specials_out(client, alice):
    _, headers = alice
    show = _show(client, headers, total_episodes=None)
    with SessionLocal() as db:
        title_id = db.get(LibraryEntry, show["id"]).title_id
        aired = utc_today() - timedelta(days=9)
        db.add_all(Episode(title_id=title_id, season=s, episode_number=1, air_date=aired) for s in (0, 1))
        db.commit()
        assert aired_episode_total(title_id, db) == 1
    client.put(f"/media/{show['id']}/episodes/1/1", json={"watched": True}, headers=headers)
    assert _entry(client, headers, show["id"])["status"] == "completed"


def test_regular_episode_count_skips_season_zero():
    watches = [EpisodeWatch(season=s, episode=1) for s in (0, 1, 2)]
    assert regular_episode_count(watches) == 2
    assert regular_episode_count([]) == 0


# ---------- a rewatch changes no progress ----------


def _coarse_completed_show(client, headers) -> dict:
    """A finished show with typed-in progress and no per-episode rows."""
    show = _show(client, headers, status="completed", episodes_watched=3)
    assert _entry(client, headers, show["id"])["episodes_watched"] == 3
    return show


def _progress(item_id: int) -> tuple:
    with SessionLocal() as db:
        entry = db.get(LibraryEntry, item_id)
        return entry.status, entry.episodes_watched, entry.last_watched_at


def test_whole_title_rewatch_keeps_typed_in_progress(client, alice):
    _, headers = alice
    show = _coarse_completed_show(client, headers)
    assert client.post(f"/media/{show['id']}/rewatch", json={}, headers=headers).status_code == 200
    assert _progress(show["id"])[:2] == (WatchStatus.completed, 3)
    assert _progress(show["id"])[2] is not None


def test_undoing_a_rewatch_keeps_progress_and_last_watched(client, alice):
    _, headers = alice
    show = _coarse_completed_show(client, headers)
    for _ in range(2):
        client.post(f"/media/{show['id']}/rewatch", json={}, headers=headers)
    before = _progress(show["id"])

    assert client.request("DELETE", f"/media/{show['id']}/rewatch", json={}, headers=headers).status_code == 200
    for event in client.get(f"/media/{show['id']}/rewatch-events", headers=headers).json():
        r = client.delete(f"/media/{show['id']}/rewatch-events/{event['id']}", headers=headers)
        assert r.status_code == 200
    status, watched, stamp = _progress(show["id"])
    assert (status, watched) == before[:2]
    # item 60: undoing a rewatch leaves the newest watch left, not the moment of the undo
    assert stamp is not None and stamp <= before[2]


def test_undo_rewatch_and_rating_edit_reach_other_sessions(client, alice):
    user, headers = alice
    show = _coarse_completed_show(client, headers)
    for _ in range(2):
        client.post(f"/media/{show['id']}/rewatch", json={}, headers=headers)
    queue = events.subscribe(user["id"], InlineLoop())
    try:
        client.request("DELETE", f"/media/{show['id']}/rewatch", json={}, headers=headers)
        assert queue.get_nowait() == "library_changed"
        event = client.get(f"/media/{show['id']}/rewatch-events", headers=headers).json()[0]
        url = f"/media/{show['id']}/rewatch-events/{event['id']}"
        assert client.patch(url, json={"rating": 70}, headers=headers).status_code == 200
        assert queue.get_nowait() == "library_changed"
    finally:
        events.unsubscribe(user["id"], queue)


# ---------- two writes at once ----------


def test_entry_deleted_during_the_season_sync_answers_404(client, alice, monkeypatch):
    _, headers = alice
    show = _show(client, headers)

    def delete_meanwhile(db, title, seasons):
        with SessionLocal() as other:
            other.delete(other.get(LibraryEntry, show["id"]))
            other.commit()

    monkeypatch.setattr(media, "ensure_seasons_synced", delete_meanwhile)
    r = client.put(f"/media/{show['id']}/episodes/1/1", json={"watched": True}, headers=headers)
    assert r.status_code == 404


def test_simultaneous_marks_take_turns(client, alice):
    """A double tap used to insert the same watch twice (500), and two quick
    toggles each counted without the other's row."""
    _, headers = alice
    show = _show(client, headers, total_episodes=20)
    barrier = threading.Barrier(6)

    def mark(episode: int) -> int:
        barrier.wait(timeout=PATIENCE_S)
        url = f"/media/{show['id']}/episodes/1/{episode}"
        return client.put(url, json={"watched": True}, headers=headers).status_code

    with ThreadPoolExecutor(6) as pool:
        assert set(pool.map(mark, [1, 1, 1, 2, 3, 4])) == {200}
    assert _watched(client, headers, show["id"]) == [(1, 1), (1, 2), (1, 3), (1, 4)]
    assert _entry(client, headers, show["id"])["episodes_watched"] == 4


def test_refreshing_a_title_counts_its_aired_episodes_once_not_per_entry(client, alice, bob, monkeypatch):
    """refresh_title_entries re-resolves every entry of one title: the aired
    episode total is a fact about the title, so it is counted once."""
    from renar_backend.catalog import progress

    for headers in (alice[1], bob[1]):
        client.post(
            "/media",
            json={
                "media_type": "tv_show",
                "title": "Dark",
                "title_id": catalog_title_id("tv_show", 70523),
                "status": "watching",
            },
            headers=headers,
        )
    db = SessionLocal()
    try:
        title = db.query(Title).filter(Title.tmdb_id == 70523).one()
        db.add_all(
            Episode(title_id=title.id, season=1, episode_number=n, air_date=utc_today() - timedelta(days=n))
            for n in (1, 2)
        )
        db.commit()
        real_count = progress.aired_episode_total
        calls = []

        def counting(title_id, session):
            calls.append(title_id)
            return real_count(title_id, session)

        monkeypatch.setattr(progress, "aired_episode_total", counting)
        progress.refresh_title_entries(db, title)
        assert len(calls) == 1
    finally:
        db.rollback()
        db.close()


def test_unmarking_an_episode_never_marked_keeps_typed_in_progress(client, alice):
    _, headers = alice
    show = _coarse_completed_show(client, headers)
    r = client.put(f"/media/{show['id']}/episodes/1/2", json={"watched": False}, headers=headers)
    assert r.status_code == 200, r.text
    r = client.post(
        f"/media/{show['id']}/episodes/bulk", json={"season": 1, "episodes": [1], "watched": False}, headers=headers
    )
    assert r.status_code == 200, r.text
    assert _progress(show["id"])[:2] == (WatchStatus.completed, 3)


def test_unmarking_the_last_watched_episode_clears_its_position(client, alice):
    _, headers = alice
    show = _show(client, headers)
    r = client.put(f"/media/{show['id']}/episodes/1/1", json={"watched": True}, headers=headers)
    assert (r.json()["item_current_season"], r.json()["item_current_episode"]) == (1, 1), r.text
    r = client.put(f"/media/{show['id']}/episodes/1/1", json={"watched": False}, headers=headers)
    assert r.status_code == 200, r.text
    entry = _entry(client, headers, show["id"])
    assert (entry["current_season"], entry["current_episode"]) == (None, None)


def test_typed_in_position_survives_an_unmark_of_an_episode_never_marked(client, alice):
    _, headers = alice
    show = _show(client, headers, episodes_watched=3, current_season=1, current_episode=3)
    r = client.put(f"/media/{show['id']}/episodes/1/2", json={"watched": False}, headers=headers)
    assert r.status_code == 200, r.text
    entry = _entry(client, headers, show["id"])
    assert (entry["current_season"], entry["current_episode"]) == (1, 3)
