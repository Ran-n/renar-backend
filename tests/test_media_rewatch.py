#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 19:46:47.098452
Revised: 2026/12/10 19:55:07.139886

Rewatch events, undo, rating edits and episode bulk marks in the media library.
"""

import pytest
from _media_helpers import _create

pytestmark = pytest.mark.regression


# ---------- undo_rewatch edge cases (1075, 1131) ----------


def test_undo_rewatch_with_no_watch_events_returns_404(client, alice):
    """DELETE /rewatch when there are no WatchEvents at all returns 404
    (line 1075 in media.py)."""
    _, headers = alice
    _create(client, headers, title="Heat", status="completed")
    # No rewatches added → no WatchEvent for the film scope at all.
    # (The initial WatchEvent from status=completed IS present but let's use
    # a raw show that was never touched.)
    show = _create(client, headers, title="Dark", media_type="tv_show")
    # PUT then immediately DELETE the watch event so there are zero WatchEvents left.
    client.put(f"/media/{show['id']}/episodes/1/1", json={"watched": True}, headers=headers)
    # Undo from episode scope where episode was never watched.
    show2 = _create(client, headers, title="Mindhunter", media_type="tv_show")
    r = client.request("DELETE", f"/media/{show2['id']}/rewatch", json={"season": 1, "episode": 1}, headers=headers)
    assert r.status_code == 404


def test_undo_rewatch_film_scope_updates_item_rating(client, alice):
    """Undoing a film rewatch falls back item.rating to the prior event's
    rating (line 1131 in media.py — item.rating = new_rating when season is None)."""
    _, headers = alice
    film = _create(client, headers, title="Heat", status="completed", rating=80)
    # Add a rewatch without a rating.
    client.post(f"/media/{film['id']}/rewatch", json={}, headers=headers)
    # Undo that rewatch — falls back to first-event rating (80).
    r = client.request("DELETE", f"/media/{film['id']}/rewatch", json={}, headers=headers)
    assert r.status_code == 200
    assert r.json()["overall_rating"] == 80


# ---------- delete_rewatch_event coverage (1186, 1197->1199) ----------


def test_delete_latest_rewatch_event_film_scope_updates_rating(client, alice):
    """Deleting the latest film-scope WatchEvent updates item.rating (line 1186)."""
    _, headers = alice
    film = _create(client, headers, title="Heat", status="completed", rating=90)
    # Add a second watch event (rewatch), rate it differently via per-event endpoint.
    client.post(f"/media/{film['id']}/rewatch", json={}, headers=headers)
    events = client.get(f"/media/{film['id']}/rewatch-events", headers=headers).json()
    latest_id = events[0]["id"]
    client.patch(f"/media/{film['id']}/rewatch-events/{latest_id}", json={"rating": 70}, headers=headers)
    # Delete the latest event → rating should fall back to 90 (first event).
    r = client.delete(f"/media/{film['id']}/rewatch-events/{latest_id}", headers=headers)
    assert r.status_code == 200
    assert r.json()["overall_rating"] == 90


def test_delete_latest_rewatch_event_episode_scope_updates_cache(client, alice):
    """Deleting the latest episode-scoped WatchEvent updates the EpisodeWatch
    cache column (lines 1197->1199 in media.py — cache_watch.rating = new_rating)."""
    _, headers = alice
    show = _create(client, headers, media_type="tv_show", title="Dark")
    client.put(f"/media/{show['id']}/episodes/1/1", json={"watched": True, "rating": 70}, headers=headers)
    client.post(f"/media/{show['id']}/rewatch", json={"season": 1, "episode": 1}, headers=headers)
    events = client.get(
        f"/media/{show['id']}/rewatch-events", params={"season": 1, "episode": 1}, headers=headers
    ).json()
    # events[0] is the rewatch (latest); rate it.
    latest_id = events[0]["id"]
    client.patch(f"/media/{show['id']}/rewatch-events/{latest_id}", json={"rating": 90}, headers=headers)
    # Delete the latest event → cache falls back to 70.
    r = client.delete(f"/media/{show['id']}/rewatch-events/{latest_id}", headers=headers)
    assert r.status_code == 200
    body = client.get(f"/media/{show['id']}/episodes", headers=headers).json()
    assert body["watched"][0]["rating"] == 70


# ---------- update_rewatch_event_rating coverage (1242, 1253->1255) ----------


def test_update_rewatch_event_rating_film_scope_updates_item_rating(client, alice):
    """PATCH on the latest film-scope WatchEvent updates item.rating (line 1242)."""
    _, headers = alice
    film = _create(client, headers, title="Heat", status="completed")
    events = client.get(f"/media/{film['id']}/rewatch-events", headers=headers).json()
    latest_id = events[0]["id"]
    r = client.patch(f"/media/{film['id']}/rewatch-events/{latest_id}", json={"rating": 85}, headers=headers)
    assert r.status_code == 200
    assert r.json()["overall_rating"] == 85


def test_update_rewatch_event_rating_episode_scope_updates_cache(client, alice):
    """PATCH on the latest episode WatchEvent propagates to EpisodeWatch.rating
    (lines 1253->1255 in media.py — cache_watch.rating = data.rating)."""
    _, headers = alice
    show = _create(client, headers, media_type="tv_show", title="Dark")
    client.put(f"/media/{show['id']}/episodes/1/1", json={"watched": True, "rating": 60}, headers=headers)
    events = client.get(
        f"/media/{show['id']}/rewatch-events", params={"season": 1, "episode": 1}, headers=headers
    ).json()
    latest_id = events[0]["id"]
    r = client.patch(f"/media/{show['id']}/rewatch-events/{latest_id}", json={"rating": 95}, headers=headers)
    assert r.status_code == 200
    body = client.get(f"/media/{show['id']}/episodes", headers=headers).json()
    assert body["watched"][0]["rating"] == 95


# ---------- _write_rating with no WatchEvent and rating=None (line 1347) ----------


def test_write_rating_noop_when_no_event_and_rating_is_none(client, alice):
    """Patching rating=None on a want_to_watch item (no WatchEvent yet) hits
    the _write_rating early return at line 1347 (if rating is None: return)."""
    _, headers = alice
    # Item created as want_to_watch — no WatchEvent exists yet.
    item = _create(client, headers, title="Heat", status="want_to_watch")
    assert item["rating"] is None
    # Patching with rating=None should be a no-op (no WatchEvent created).
    r = client.patch(f"/media/{item['id']}", json={"rating": None}, headers=headers)
    assert r.status_code == 200
    assert r.json()["rating"] is None


# ---------- set_episode with watched=False on unwatched ep (branch 1408->1420) ----------


def test_set_episode_unwatch_never_watched_is_noop(client, alice):
    """PUT /episodes/1/1 with watched=False on an episode that was never marked
    watched takes the elif-is-False branch (1408->1420), a clean no-op."""
    _, headers = alice
    show = _create(client, headers, media_type="tv_show", title="Dark")
    r = client.put(f"/media/{show['id']}/episodes/1/1", json={"watched": False}, headers=headers)
    assert r.status_code == 200
    assert r.json()["item_episodes_watched"] == 0


# ---------- bulk_episodes re-marking already-marked episodes (branch 1451->1443) ----------


def test_bulk_episodes_remark_already_watched_is_noop(client, alice):
    """Bulk-marking episodes that are already marked watched — the inner
    if/elif in the loop both miss, looping back via branch 1451->1443."""
    _, headers = alice
    show = _create(client, headers, media_type="tv_show", title="Dark", total_episodes=5)
    # Mark ep 1 & 2 watched first.
    client.post(
        f"/media/{show['id']}/episodes/bulk",
        json={"season": 1, "episodes": [1, 2], "watched": True},
        headers=headers,
    )
    # Bulk-mark the same eps again (already exist → neither branch taken).
    r = client.post(
        f"/media/{show['id']}/episodes/bulk",
        json={"season": 1, "episodes": [1, 2], "watched": True},
        headers=headers,
    )
    assert r.status_code == 200
    assert r.json()["item_episodes_watched"] == 2


# ---------- list_rewatch_events boundary (pass 2 audit) ----------


def test_list_rewatch_events_limit_rejects_out_of_range(client, alice):
    """limit must be 1-200; out-of-range values are rejected with 422."""
    _, headers = alice
    film = _create(client, headers, title="Heat", status="completed")
    r = client.get(f"/media/{film['id']}/rewatch-events", params={"limit": 0}, headers=headers)
    assert r.status_code == 422
    r = client.get(f"/media/{film['id']}/rewatch-events", params={"limit": 201}, headers=headers)
    assert r.status_code == 422


def test_list_rewatch_events_offset_pagination(client, alice):
    """offset>0 skips that many events; combined with limit the caller can
    page through a long history without receiving an unbounded response."""
    _, headers = alice
    film = _create(client, headers, title="Heat", status="completed")
    # 3 rewatches on top of the initial watch event = 4 total
    for _ in range(3):
        client.post(f"/media/{film['id']}/rewatch", json={}, headers=headers)

    all_events = client.get(f"/media/{film['id']}/rewatch-events", headers=headers).json()
    assert len(all_events) == 4

    # offset=1 should skip the newest event (newest-first ordering)
    page = client.get(f"/media/{film['id']}/rewatch-events", params={"limit": 2, "offset": 1}, headers=headers).json()
    assert len(page) == 2
    assert page[0]["id"] == all_events[1]["id"]
