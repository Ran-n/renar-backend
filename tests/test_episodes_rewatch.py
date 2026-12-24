#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 19:48:31.445412
Revised: 2026/12/24 20:21:41.633508

Episode and whole-title rewatches, rewatch rating and the undo of a rewatch.
"""

import threading
import time
from concurrent.futures import ThreadPoolExecutor

from _episode_helpers import _show, _watched
from _waits import PATIENCE_S

from renar_backend.routers import media as media_router

# ---------- rewatch ----------


def test_whole_item_rewatch_counts(client, alice):
    _, headers = alice
    film = client.post("/media", json={"media_type": "film", "title": "Heat"}, headers=headers).json()
    client.patch(f"/media/{film['id']}", json={"status": "completed"}, headers=headers)
    for _ in range(2):
        r = client.post(f"/media/{film['id']}/rewatch", json={}, headers=headers)
        assert r.status_code == 200
    assert r.json()["rewatch_count"] == 2


def test_rewatch_unfinished_title_rejected(client, alice):
    _, headers = alice
    film = client.post("/media", json={"media_type": "film", "title": "Heat"}, headers=headers).json()
    r = client.post(f"/media/{film['id']}/rewatch", json={}, headers=headers)
    assert r.status_code == 422


def test_rewatching_completed_film_keeps_status_completed(client, alice):
    _, headers = alice
    film = client.post("/media", json={"media_type": "film", "title": "Heat"}, headers=headers).json()
    client.patch(f"/media/{film['id']}", json={"status": "completed"}, headers=headers)
    r = client.post(f"/media/{film['id']}/rewatch", json={}, headers=headers)
    assert r.json()["item_status"] == "completed"
    r = client.request("DELETE", f"/media/{film['id']}/rewatch", json={}, headers=headers)
    assert r.json()["item_status"] == "completed"


def test_list_and_delete_specific_rewatch_event(client, alice):
    _, headers = alice
    film = client.post("/media", json={"media_type": "film", "title": "Heat"}, headers=headers).json()
    client.patch(f"/media/{film['id']}", json={"status": "completed"}, headers=headers)
    for _ in range(3):
        client.post(f"/media/{film['id']}/rewatch", json={}, headers=headers)

    events = client.get(f"/media/{film['id']}/rewatch-events", headers=headers).json()
    # 3 rewatches + the 1 initial-watch event created by the status=completed
    # PATCH above (film first-watch, is_initial=True — excluded from
    # rewatch_count but still a real WatchEvent row in the raw list)
    assert len(events) == 4
    assert all("id" in e and "watched_at" in e for e in events)

    middle_id = events[1]["id"]
    r = client.delete(f"/media/{film['id']}/rewatch-events/{middle_id}", headers=headers)
    assert r.status_code == 200
    assert r.json()["rewatch_count"] == 2

    remaining = client.get(f"/media/{film['id']}/rewatch-events", headers=headers).json()
    assert middle_id not in [e["id"] for e in remaining]


def test_delete_rewatch_event_not_found(client, alice):
    _, headers = alice
    film = client.post("/media", json={"media_type": "film", "title": "Heat"}, headers=headers).json()
    r = client.delete(f"/media/{film['id']}/rewatch-events/999999", headers=headers)
    assert r.status_code == 404


def test_deleting_latest_rewatch_event_falls_back_cache_rating(client, alice):
    # Deleting the newest event (via the per-event trash icon, not undo_
    # rewatch) must refresh the cache rating too — otherwise the headline
    # kept showing the just-deleted event's rating with nothing backing it.
    _, headers = alice
    show = _show(client, headers)
    client.put(f"/media/{show['id']}/episodes/1/1", json={"watched": True, "rating": 40}, headers=headers)
    client.post(f"/media/{show['id']}/rewatch", json={"season": 1, "episode": 1}, headers=headers)

    events = client.get(f"/media/{show['id']}/rewatch-events?season=1&episode=1", headers=headers).json()
    latest_id = events[0]["id"]
    client.patch(f"/media/{show['id']}/rewatch-events/{latest_id}", json={"rating": 90}, headers=headers)
    body = client.get(f"/media/{show['id']}/episodes", headers=headers).json()
    assert body["watched"][0]["rating"] == 90

    r = client.delete(f"/media/{show['id']}/rewatch-events/{latest_id}", headers=headers)
    assert r.status_code == 200

    # Falls back to the first watch's rating (40), not left stuck at 90.
    body = client.get(f"/media/{show['id']}/episodes", headers=headers).json()
    assert body["watched"][0]["rating"] == 40


def test_deleting_non_latest_rewatch_event_does_not_change_cache_rating(client, alice):
    # A bare rewatch (no rating attached) never syncs the cache column in the
    # first place — it stays at whatever the previous watch-through set it to,
    # until something explicitly rates the new latest watch-through (see
    # test_editing_non_latest_watch_event_rating_does_not_change_headline).
    # Deleting the OLD (non-latest, but still cache-sourcing) event here must
    # not retroactively yank the cache down to the still-unrated latest rewatch.
    _, headers = alice
    show = _show(client, headers)
    client.put(f"/media/{show['id']}/episodes/1/1", json={"watched": True, "rating": 40}, headers=headers)
    client.post(f"/media/{show['id']}/rewatch", json={"season": 1, "episode": 1}, headers=headers)

    events = client.get(f"/media/{show['id']}/rewatch-events?season=1&episode=1", headers=headers).json()
    oldest_id = events[-1]["id"]  # the initial event — not the scope's latest (the rewatch is)
    client.delete(f"/media/{show['id']}/rewatch-events/{oldest_id}", headers=headers)

    body = client.get(f"/media/{show['id']}/episodes", headers=headers).json()
    assert body["watched"][0]["rating"] == 40  # untouched — the deleted event wasn't the cache source


def test_episode_rewatch_counts(client, alice):
    _, headers = alice
    show = _show(client, headers)
    client.put(f"/media/{show['id']}/episodes/1/1", json={"watched": True}, headers=headers)
    client.post(f"/media/{show['id']}/rewatch", json={"season": 1, "episode": 1}, headers=headers)
    body = client.get(f"/media/{show['id']}/episodes", headers=headers).json()
    assert body["watched"][0]["rewatch_count"] == 1
    assert _watched(client, headers, show["id"]) == [(1, 1)]


def test_rewatch_unwatched_episode_rejected(client, alice):
    _, headers = alice
    show = _show(client, headers)
    r = client.post(f"/media/{show['id']}/rewatch", json={"season": 1, "episode": 1}, headers=headers)
    assert r.status_code == 422
    assert _watched(client, headers, show["id"]) == []


def test_rewatch_season_without_episode_rejected(client, alice):
    _, headers = alice
    show = _show(client, headers)
    r = client.post(f"/media/{show['id']}/rewatch", json={"season": 1}, headers=headers)
    assert r.status_code == 422


# ---------- undo rewatch ----------


def test_undo_rewatch_decrements_without_unwatching(client, alice):
    _, headers = alice
    show = _show(client, headers)
    client.put(f"/media/{show['id']}/episodes/1/1", json={"watched": True}, headers=headers)
    client.post(f"/media/{show['id']}/rewatch", json={"season": 1, "episode": 1}, headers=headers)
    client.post(f"/media/{show['id']}/rewatch", json={"season": 1, "episode": 1}, headers=headers)
    body = client.get(f"/media/{show['id']}/episodes", headers=headers).json()
    assert body["watched"][0]["rewatch_count"] == 2

    r = client.request("DELETE", f"/media/{show['id']}/rewatch", json={"season": 1, "episode": 1}, headers=headers)
    assert r.status_code == 200
    body = client.get(f"/media/{show['id']}/episodes", headers=headers).json()
    assert body["watched"][0]["rewatch_count"] == 1
    # still watched — undo only removed the extra rewatch, not the watch itself
    assert _watched(client, headers, show["id"]) == [(1, 1)]


def test_undo_rewatch_falls_back_to_previous_rating(client, alice):
    """Undoing the latest rewatch falls back to the previously-latest
    WatchEvent's rating (the first watch, rated 90) rather than always
    clearing to None. rating_cleared is False because the cache column value
    (90) did not change."""
    _, headers = alice
    show = _show(client, headers)
    client.put(f"/media/{show['id']}/episodes/1/1", json={"watched": True, "rating": 90}, headers=headers)
    client.post(f"/media/{show['id']}/rewatch", json={"season": 1, "episode": 1}, headers=headers)

    r = client.request("DELETE", f"/media/{show['id']}/rewatch", json={"season": 1, "episode": 1}, headers=headers)
    assert r.status_code == 200
    # Cache stays at 90 (the first-watch rating), so nothing "cleared"
    assert r.json()["rating_cleared"] is False

    body = client.get(f"/media/{show['id']}/episodes", headers=headers).json()
    assert body["watched"][0]["rating"] == 90
    assert body["watched"][0]["rewatch_count"] == 0


def test_undo_rewatch_falls_back_to_none_when_previous_unrated(client, alice):
    """When the previous (now-latest after undo) WatchEvent had no rating,
    the cache column becomes None and rating_cleared is True."""
    _, headers = alice
    show = _show(client, headers)
    # First watch, no rating
    client.put(f"/media/{show['id']}/episodes/1/1", json={"watched": True}, headers=headers)
    # Rate via rewatch endpoint (creates a new WatchEvent, unrated)
    client.post(f"/media/{show['id']}/rewatch", json={"season": 1, "episode": 1}, headers=headers)
    # Rate the rewatch via the per-event endpoint
    body = client.get(f"/media/{show['id']}/rewatch-events", params={"season": 1, "episode": 1}, headers=headers).json()
    latest_event_id = body[0]["id"]
    client.patch(
        f"/media/{show['id']}/rewatch-events/{latest_event_id}",
        json={"rating": 80},
        headers=headers,
    )

    # Undo the rewatch — falls back to the first-watch WatchEvent (rating=None)
    r = client.request("DELETE", f"/media/{show['id']}/rewatch", json={"season": 1, "episode": 1}, headers=headers)
    assert r.status_code == 200
    assert r.json()["rating_cleared"] is True  # 80 → None: a genuine change

    body = client.get(f"/media/{show['id']}/episodes", headers=headers).json()
    assert body["watched"][0]["rating"] is None
    assert body["watched"][0]["rewatch_count"] == 0


def test_undo_rewatch_without_rating_reports_not_cleared(client, alice):
    _, headers = alice
    show = _show(client, headers)
    client.put(f"/media/{show['id']}/episodes/1/1", json={"watched": True}, headers=headers)
    client.post(f"/media/{show['id']}/rewatch", json={"season": 1, "episode": 1}, headers=headers)

    r = client.request("DELETE", f"/media/{show['id']}/rewatch", json={"season": 1, "episode": 1}, headers=headers)
    assert r.status_code == 200
    # Previous WatchEvent (first watch) also has no rating, so nothing changed
    assert r.json()["rating_cleared"] is False


def test_undo_rewatch_with_only_the_first_watch_is_404_and_keeps_it(client, alice):
    """DELETE /rewatch removes only a rewatch. The first watch (its WatchEvent
    and the EpisodeWatch row) has nothing to undo here: 404, and it stays."""
    _, headers = alice
    show = _show(client, headers)
    client.put(f"/media/{show['id']}/episodes/1/1", json={"watched": True}, headers=headers)
    r = client.request("DELETE", f"/media/{show['id']}/rewatch", json={"season": 1, "episode": 1}, headers=headers)
    assert (r.status_code, r.json()["detail"]) == (404, "No rewatch to undo")
    body = client.get(f"/media/{show['id']}/episodes", headers=headers).json()
    assert [(w["season"], w["episode"]) for w in body["watched"]] == [(1, 1)]
    assert body["watched"][0]["rewatch_count"] == 0


def test_undo_rewatch_season_without_episode_rejected(client, alice):
    _, headers = alice
    show = _show(client, headers)
    r = client.request("DELETE", f"/media/{show['id']}/rewatch", json={"season": 1}, headers=headers)
    assert r.status_code == 422


def test_undo_whole_item_rewatch(client, alice):
    _, headers = alice
    film = client.post("/media", json={"media_type": "film", "title": "Heat"}, headers=headers).json()
    client.patch(f"/media/{film['id']}", json={"status": "completed"}, headers=headers)
    client.post(f"/media/{film['id']}/rewatch", json={}, headers=headers)
    r = client.post(f"/media/{film['id']}/rewatch", json={}, headers=headers)
    assert r.json()["rewatch_count"] == 2

    r = client.request("DELETE", f"/media/{film['id']}/rewatch", json={}, headers=headers)
    assert r.status_code == 200
    assert r.json()["rewatch_count"] == 1


# ---------- combined score ----------


def test_combined_score_needs_all_episodes_rated(client, alice):
    _, headers = alice
    show = _show(client, headers, total_episodes=2, rating=8)
    client.put(
        f"/media/{show['id']}/episodes/1/1",
        json={"watched": True, "rating": 6},
        headers=headers,
    )
    body = client.get(f"/media/{show['id']}/episodes", headers=headers).json()
    assert body["combined_score"] is None  # only 1 of 2 episodes rated

    client.put(
        f"/media/{show['id']}/episodes/1/2",
        json={"watched": True, "rating": 10},
        headers=headers,
    )
    body = client.get(f"/media/{show['id']}/episodes", headers=headers).json()
    assert body["episode_avg"] == 8.0
    assert body["combined_score"] == 8.0


def _film_with_rewatches(client, headers, count: int) -> dict:
    film = client.post("/media", json={"media_type": "film", "title": "Heat"}, headers=headers).json()
    client.patch(f"/media/{film['id']}", json={"status": "completed"}, headers=headers)
    for _ in range(count):
        client.post(f"/media/{film['id']}/rewatch", json={}, headers=headers)
    return film


def _undo(client, headers, film_id: int):
    return client.request("DELETE", f"/media/{film_id}/rewatch", json={}, headers=headers)


def test_a_second_undo_with_no_rewatch_left_is_404(client, alice):
    _, headers = alice
    film = _film_with_rewatches(client, headers, 1)
    assert _undo(client, headers, film["id"]).status_code == 200
    assert _undo(client, headers, film["id"]).status_code == 404


def test_two_undos_at_once_each_remove_one_rewatch(client, alice, monkeypatch):
    """The second undo waits for the first one's entry lock, then reads the rewatch the first left:
    both answer 200 and no rewatch is left. Without the lock both read the same newest rewatch, and
    the first undo's delete finds nothing to remove."""
    _, headers = alice
    film = _film_with_rewatches(client, headers, 2)
    first_read, release = threading.Event(), threading.Event()
    real_latest = media_router.latest_rewatch

    def _hold_the_first_read(*args, **kwargs):
        row = real_latest(*args, **kwargs)
        if not first_read.is_set():
            first_read.set()
            release.wait(timeout=PATIENCE_S)
        return row

    monkeypatch.setattr(media_router, "latest_rewatch", _hold_the_first_read)
    with ThreadPoolExecutor(max_workers=2) as pool:
        try:
            first = pool.submit(_undo, client, headers, film["id"])
            assert first_read.wait(timeout=PATIENCE_S)
            second = pool.submit(_undo, client, headers, film["id"])
            time.sleep(0.5)  # with the lock the second undo waits here; without it, it finishes now
            release.set()
            assert first.result(timeout=PATIENCE_S).status_code == 200
            assert second.result(timeout=PATIENCE_S).status_code == 200
        finally:
            release.set()
    events = client.get(f"/media/{film['id']}/rewatch-events", headers=headers).json()
    assert [event["is_initial"] for event in events] == [True]
