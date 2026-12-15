#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 19:48:31.598555
Revised: 2026/12/13 21:51:13.989558

Community episode ratings, and per-rewatch rating events.
"""

from _catalog_helpers import catalog_title_id
from _episode_helpers import _show

from renar_backend.database import SessionLocal
from renar_backend.models import EpisodeWatch, LibraryEntry, Title, WatchEvent

# ---------- community episode ratings ----------


def test_episode_ratings_average_across_users(client, alice, bob):
    _, alice_headers = alice
    _, bob_headers = bob
    alice_show = _show(client, alice_headers, title_id=catalog_title_id("tv_show", 70523, "Dark"))
    bob_show = _show(client, bob_headers, title_id=catalog_title_id("tv_show", 70523, "Dark"))
    client.put(f"/media/{alice_show['id']}/episodes/1/1", json={"watched": True, "rating": 80}, headers=alice_headers)
    client.put(f"/media/{bob_show['id']}/episodes/1/1", json={"watched": True, "rating": 60}, headers=bob_headers)

    r = client.get(
        "/media/episode-ratings",
        params={"title_id": catalog_title_id("tv_show", 70523), "season": 1, "episode": 1},
        headers=alice_headers,
    )
    assert r.status_code == 200
    assert r.json() == {"average": 70, "count": 2}


def test_episode_ratings_ignores_other_episodes(client, alice):
    _, headers = alice
    show = _show(client, headers, title_id=catalog_title_id("tv_show", 70523, "Dark"))
    client.put(f"/media/{show['id']}/episodes/1/1", json={"watched": True, "rating": 80}, headers=headers)
    client.put(f"/media/{show['id']}/episodes/1/2", json={"watched": True, "rating": 20}, headers=headers)

    r = client.get(
        "/media/episode-ratings",
        params={"title_id": catalog_title_id("tv_show", 70523), "season": 1, "episode": 1},
        headers=headers,
    )
    assert r.json() == {"average": 80, "count": 1}


def test_episode_ratings_no_data(client, alice):
    _, headers = alice
    r = client.get(
        "/media/episode-ratings",
        params={"title_id": catalog_title_id("tv_show", 999999, "Unrated"), "season": 1, "episode": 1},
        headers=headers,
    )
    assert r.status_code == 200
    assert r.json() == {"average": None, "count": 0}


def test_episode_ratings_unknown_title_is_not_found(client, alice):
    _, headers = alice
    r = client.get(
        "/media/episode-ratings",
        params={"title_id": 2_000_000_000, "season": 1, "episode": 1},
        headers=headers,
    )
    assert r.status_code == 404
    assert r.json()["detail"] == "Not found"


def test_episode_ratings_average_updates_when_rating_changed(client, alice, bob):
    _, alice_headers = alice
    _, bob_headers = bob
    alice_show = _show(client, alice_headers, title_id=catalog_title_id("tv_show", 70523, "Dark"))
    bob_show = _show(client, bob_headers, title_id=catalog_title_id("tv_show", 70523, "Dark"))
    client.put(f"/media/{alice_show['id']}/episodes/1/1", json={"watched": True, "rating": 80}, headers=alice_headers)
    client.put(f"/media/{bob_show['id']}/episodes/1/1", json={"watched": True, "rating": 60}, headers=bob_headers)
    client.put(f"/media/{alice_show['id']}/episodes/1/1", json={"watched": True, "rating": 40}, headers=alice_headers)

    r = client.get(
        "/media/episode-ratings",
        params={"title_id": catalog_title_id("tv_show", 70523), "season": 1, "episode": 1},
        headers=alice_headers,
    )
    assert r.json() == {"average": 50, "count": 2}


def test_episode_ratings_drops_when_rating_cleared(client, alice, bob):
    _, alice_headers = alice
    _, bob_headers = bob
    alice_show = _show(client, alice_headers, title_id=catalog_title_id("tv_show", 70523, "Dark"))
    bob_show = _show(client, bob_headers, title_id=catalog_title_id("tv_show", 70523, "Dark"))
    client.put(f"/media/{alice_show['id']}/episodes/1/1", json={"watched": True, "rating": 80}, headers=alice_headers)
    client.put(f"/media/{bob_show['id']}/episodes/1/1", json={"watched": True, "rating": 60}, headers=bob_headers)
    # re-PUT with no rating field (defaults to None) clears alice's rating
    # without unmarking the episode as watched
    client.put(f"/media/{alice_show['id']}/episodes/1/1", json={"watched": True}, headers=alice_headers)

    r = client.get(
        "/media/episode-ratings",
        params={"title_id": catalog_title_id("tv_show", 70523), "season": 1, "episode": 1},
        headers=alice_headers,
    )
    assert r.json() == {"average": 60, "count": 1}


def test_episode_ratings_drops_when_episode_unwatched(client, alice, bob):
    _, alice_headers = alice
    _, bob_headers = bob
    alice_show = _show(client, alice_headers, title_id=catalog_title_id("tv_show", 70523, "Dark"))
    bob_show = _show(client, bob_headers, title_id=catalog_title_id("tv_show", 70523, "Dark"))
    client.put(f"/media/{alice_show['id']}/episodes/1/1", json={"watched": True, "rating": 80}, headers=alice_headers)
    client.put(f"/media/{bob_show['id']}/episodes/1/1", json={"watched": True, "rating": 60}, headers=bob_headers)
    # unmark watched entirely — deletes the underlying EpisodeWatch row
    client.put(f"/media/{alice_show['id']}/episodes/1/1", json={"watched": False}, headers=alice_headers)

    r = client.get(
        "/media/episode-ratings",
        params={"title_id": catalog_title_id("tv_show", 70523), "season": 1, "episode": 1},
        headers=alice_headers,
    )
    assert r.json() == {"average": 60, "count": 1}


# ---------- per-rewatch ratings ----------


def test_first_episode_watch_creates_watch_event_with_rating(client, alice):
    """Rating a title/episode for the first time (no prior rewatch) creates
    exactly one WatchEvent with that rating."""
    _, headers = alice
    show = _show(client, headers)
    client.put(f"/media/{show['id']}/episodes/1/1", json={"watched": True, "rating": 85}, headers=headers)

    db = SessionLocal()
    try:
        events = db.query(WatchEvent).filter(WatchEvent.media_item_id == show["id"]).all()
        assert len(events) == 1
        assert events[0].rating == 85
        assert events[0].season == 1
        assert events[0].episode == 1
        assert events[0].is_initial is True
    finally:
        db.close()


def test_rewatch_creates_second_watch_event_and_headline_stays_latest(client, alice):
    """A rewatch creates a second WatchEvent. The headline rating follows only
    the latest WatchEvent's rating, not a sum of both — the community aggregate
    (episode_rating_aggregates) also reflects only the one cached value."""
    _, headers = alice
    show = _show(client, headers, title_id=catalog_title_id("tv_show", 70523, "Dark"))

    # First watch: rate 70
    client.put(f"/media/{show['id']}/episodes/1/1", json={"watched": True, "rating": 70}, headers=headers)
    # Rewatch (no rating yet)
    client.post(f"/media/{show['id']}/rewatch", json={"season": 1, "episode": 1}, headers=headers)

    db = SessionLocal()
    try:
        events = db.query(WatchEvent).filter(WatchEvent.media_item_id == show["id"]).all()
        assert len(events) == 2
    finally:
        db.close()

    # Rate the rewatch (the new latest event) via the per-event endpoint
    history = client.get(
        f"/media/{show['id']}/rewatch-events", params={"season": 1, "episode": 1}, headers=headers
    ).json()
    latest_event_id = history[0]["id"]  # newest first
    client.patch(
        f"/media/{show['id']}/rewatch-events/{latest_event_id}",
        json={"rating": 90},
        headers=headers,
    )

    # Headline rating is 90 (the rewatch), NOT 160 or an average of 70+90
    body = client.get(f"/media/{show['id']}/episodes", headers=headers).json()
    assert body["watched"][0]["rating"] == 90

    # Community aggregate reflects only the one cached EpisodeWatch.rating
    r = client.get(
        "/media/episode-ratings",
        params={"title_id": catalog_title_id("tv_show", 70523), "season": 1, "episode": 1},
        headers=headers,
    )
    assert r.json() == {"average": 90, "count": 1}


def test_editing_non_latest_watch_event_rating_does_not_change_headline(client, alice):
    """Editing a non-latest (historical) WatchEvent's rating does NOT change
    the item's headline rating or the community aggregate."""
    _, headers = alice
    show = _show(client, headers, title_id=catalog_title_id("tv_show", 70523, "Dark"))

    client.put(f"/media/{show['id']}/episodes/1/1", json={"watched": True, "rating": 70}, headers=headers)
    client.post(f"/media/{show['id']}/rewatch", json={"season": 1, "episode": 1}, headers=headers)

    history = client.get(
        f"/media/{show['id']}/rewatch-events", params={"season": 1, "episode": 1}, headers=headers
    ).json()
    # History is newest-first; the LAST entry is the oldest (initial watch, rating=70)
    oldest_event_id = history[-1]["id"]

    # Edit the historical (non-latest) event rating — should NOT propagate
    r = client.patch(
        f"/media/{show['id']}/rewatch-events/{oldest_event_id}",
        json={"rating": 50},
        headers=headers,
    )
    assert r.status_code == 200

    body = client.get(f"/media/{show['id']}/episodes", headers=headers).json()
    # Cache column (EpisodeWatch.rating) stays at 70: it was set by the initial
    # set_episode call and a rewatch does NOT reset it (no rating was attached
    # to the rewatch event). Editing the historical non-latest event to 50 must
    # NOT propagate to the cache either — only the latest event drives the cache.
    assert body["watched"][0]["rating"] == 70


def test_editing_latest_watch_event_rating_updates_headline_and_aggregate(client, alice):
    """Editing the LATEST WatchEvent's rating updates the headline/aggregate."""
    _, headers = alice
    show = _show(client, headers, title_id=catalog_title_id("tv_show", 70523, "Dark"))

    client.put(f"/media/{show['id']}/episodes/1/1", json={"watched": True, "rating": 70}, headers=headers)

    history = client.get(
        f"/media/{show['id']}/rewatch-events", params={"season": 1, "episode": 1}, headers=headers
    ).json()
    latest_event_id = history[0]["id"]

    r = client.patch(
        f"/media/{show['id']}/rewatch-events/{latest_event_id}",
        json={"rating": 95},
        headers=headers,
    )
    assert r.status_code == 200

    body = client.get(f"/media/{show['id']}/episodes", headers=headers).json()
    assert body["watched"][0]["rating"] == 95

    r = client.get(
        "/media/episode-ratings",
        params={"title_id": catalog_title_id("tv_show", 70523), "season": 1, "episode": 1},
        headers=headers,
    )
    assert r.json() == {"average": 95, "count": 1}


def test_undo_rewatch_falls_back_headline_to_previous_watch_through_rating(client, alice):
    """After two rated watch-throughs, undo_rewatch falls back the headline
    rating to the now-remaining (first-watch) event's rating, not to None."""
    _, headers = alice
    show = _show(client, headers)

    # First watch: rated 80
    client.put(f"/media/{show['id']}/episodes/1/1", json={"watched": True, "rating": 80}, headers=headers)
    # Rewatch
    client.post(f"/media/{show['id']}/rewatch", json={"season": 1, "episode": 1}, headers=headers)
    # Rate the rewatch via the per-event endpoint
    history = client.get(
        f"/media/{show['id']}/rewatch-events", params={"season": 1, "episode": 1}, headers=headers
    ).json()
    client.patch(
        f"/media/{show['id']}/rewatch-events/{history[0]['id']}",
        json={"rating": 90},
        headers=headers,
    )

    # Headline is 90 (the rewatch)
    body = client.get(f"/media/{show['id']}/episodes", headers=headers).json()
    assert body["watched"][0]["rating"] == 90

    # Undo the rewatch → falls back to the first-watch event (rating 80)
    r = client.request("DELETE", f"/media/{show['id']}/rewatch", json={"season": 1, "episode": 1}, headers=headers)
    assert r.status_code == 200
    assert r.json()["rating_cleared"] is True  # 90 → 80: genuinely changed

    body = client.get(f"/media/{show['id']}/episodes", headers=headers).json()
    assert body["watched"][0]["rating"] == 80
    assert body["watched"][0]["rewatch_count"] == 0


def test_patch_rewatch_event_not_found(client, alice):
    """PATCH on a nonexistent event id returns 404."""
    _, headers = alice
    film = client.post("/media", json={"media_type": "film", "title": "Heat"}, headers=headers).json()
    r = client.patch(f"/media/{film['id']}/rewatch-events/999999", json={"rating": 80}, headers=headers)
    assert r.status_code == 404


def test_list_rewatch_events_includes_rating(client, alice):
    """list_rewatch_events returns rating in each event dict."""
    _, headers = alice
    show = _show(client, headers)
    client.put(f"/media/{show['id']}/episodes/1/1", json={"watched": True, "rating": 75}, headers=headers)

    events = client.get(
        f"/media/{show['id']}/rewatch-events", params={"season": 1, "episode": 1}, headers=headers
    ).json()
    assert len(events) == 1
    assert "rating" in events[0]
    assert events[0]["rating"] == 75


def test_migration_backfill_rated_items_get_watch_event(client, alice):
    """Verify the migration backfill logic: a rated episode that has no prior
    WatchEvent should produce exactly one WatchEvent via the application's
    normal path (set_episode). This is an integration check of the live code
    path, not a direct test of the Alembic migration SQL (which is run against
    a real DB, not the in-memory test schema)."""
    _, headers = alice
    show = _show(client, headers)
    client.put(f"/media/{show['id']}/episodes/1/2", json={"watched": True, "rating": 88}, headers=headers)

    db = SessionLocal()
    try:
        events = (
            db.query(WatchEvent)
            .filter(WatchEvent.media_item_id == show["id"], WatchEvent.season == 1, WatchEvent.episode == 2)
            .all()
        )
        assert len(events) == 1
        assert events[0].rating == 88

        # The EpisodeWatch cache column is in sync with the WatchEvent
        ew = (
            db.query(EpisodeWatch)
            .filter(EpisodeWatch.media_item_id == show["id"], EpisodeWatch.season == 1, EpisodeWatch.episode == 2)
            .first()
        )
        assert ew is not None
        assert ew.rating == 88
    finally:
        db.close()


def test_film_patch_rating_creates_watch_event_and_updates_aggregate(client, alice):
    """PATCH /media/{id} with a rating for a film (via update_media) writes
    through to WatchEvent.rating and keeps the community aggregate in sync."""
    _, headers = alice
    film = client.post(
        "/media", json={"media_type": "film", "title": "Heat", "status": "completed"}, headers=headers
    ).json()

    r = client.patch(f"/media/{film['id']}", json={"rating": 82}, headers=headers)
    assert r.status_code == 200
    assert r.json()["rating"] == 82

    db = SessionLocal()
    try:
        events = db.query(WatchEvent).filter(WatchEvent.media_item_id == film["id"]).all()
        # create_media with status=completed → 1 WatchEvent; _write_rating finds it and sets rating
        assert any(e.rating == 82 for e in events)

        entry = db.query(LibraryEntry).filter(LibraryEntry.id == film["id"]).first()
        assert entry.rating == 82

        title = db.query(Title).filter(Title.id == entry.title_id).first()
        assert title.rating_sum == 82
        assert title.rating_count == 1
    finally:
        db.close()


def test_a_pilot_numbered_zero_has_its_rating_read(client, alice):
    _, headers = alice
    show = _show(client, headers, title_id=catalog_title_id("tv_show", 70523, "Dark"))
    r = client.put(f"/media/{show['id']}/episodes/1/0", json={"watched": True, "rating": 70}, headers=headers)
    assert r.status_code == 200, r.text
    params = {"title_id": catalog_title_id("tv_show", 70523), "season": 1, "episode": 0}
    assert client.get("/media/episode-ratings", params=params, headers=headers).json() == {"average": 70, "count": 1}
