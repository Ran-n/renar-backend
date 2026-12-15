#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 19:46:46.938181
Revised: 2026/12/10 19:55:07.072468

Community ratings: per-title averages, batch reads, aggregate maintenance and status reverts.
"""

import pytest
from _catalog_helpers import catalog_title_id
from _media_helpers import _create

from renar_backend.database import SessionLocal
from renar_backend.models import WatchEvent

pytestmark = pytest.mark.regression


# ---------- community ratings ----------


def test_ratings_average_across_users(client, alice, bob):
    _, alice_headers = alice
    _, bob_headers = bob
    _create(client, alice_headers, title_id=catalog_title_id("film", 949, "Heat"), rating=80)
    _create(client, bob_headers, title_id=catalog_title_id("film", 949, "Heat"), rating=70)
    r = client.get("/media/ratings", params={"title_id": catalog_title_id("film", 949)}, headers=alice_headers)
    assert r.status_code == 200
    assert r.json() == {"average": 75, "count": 2}


def test_ratings_by_title_when_no_tmdb_id(client, alice):
    _, headers = alice
    _create(client, headers, rating=8)
    r = client.get("/media/ratings", params={"media_type": "film", "title": "Heat"}, headers=headers)
    assert r.json() == {"average": 8.0, "count": 1}


def test_ratings_requires_title_id_or_title(client, alice):
    _, headers = alice
    r = client.get("/media/ratings", params={"media_type": "film"}, headers=headers)
    assert r.status_code == 422


def test_ratings_batch(client, alice, bob):
    _, alice_headers = alice
    _, bob_headers = bob
    heat = catalog_title_id("film", 949, "Heat")
    alien = catalog_title_id("film", 27205, "Alien")
    _create(client, alice_headers, title_id=heat, rating=80)
    _create(client, bob_headers, title_id=heat, rating=70)
    _create(client, alice_headers, title_id=alien, rating=60)
    r = client.post("/media/ratings/batch", json={"title_ids": [heat, alien, 2_000_000_000]}, headers=alice_headers)
    assert r.status_code == 200
    assert r.json() == {
        str(heat): {"average": 75, "count": 2},
        str(alien): {"average": 60, "count": 1},
    }


def test_ratings_batch_requires_at_least_one_id(client, alice):
    _, headers = alice
    r = client.post("/media/ratings/batch", json={"title_ids": []}, headers=headers)
    assert r.status_code == 422


# ---------- rating aggregate maintenance (titles.rating_sum/rating_count,
# trigger-maintained — see db_triggers.py) ----------


def test_ratings_average_updates_when_rating_changed(client, alice, bob):
    _, alice_headers = alice
    _, bob_headers = bob
    alice_item = _create(client, alice_headers, title_id=catalog_title_id("film", 949, "Heat"), rating=80)
    _create(client, bob_headers, title_id=catalog_title_id("film", 949, "Heat"), rating=70)
    r = client.patch(f"/media/{alice_item['id']}", json={"rating": 60}, headers=alice_headers)
    assert r.status_code == 200
    r = client.get("/media/ratings", params={"title_id": catalog_title_id("film", 949)}, headers=alice_headers)
    assert r.json() == {"average": 65, "count": 2}


def test_ratings_average_drops_when_rating_cleared(client, alice, bob):
    _, alice_headers = alice
    _, bob_headers = bob
    alice_item = _create(client, alice_headers, title_id=catalog_title_id("film", 949, "Heat"), rating=80)
    _create(client, bob_headers, title_id=catalog_title_id("film", 949, "Heat"), rating=70)
    r = client.patch(f"/media/{alice_item['id']}", json={"rating": None}, headers=alice_headers)
    assert r.status_code == 200
    r = client.get("/media/ratings", params={"title_id": catalog_title_id("film", 949)}, headers=alice_headers)
    assert r.json() == {"average": 70, "count": 1}


def test_ratings_average_drops_when_item_deleted(client, alice, bob):
    _, alice_headers = alice
    _, bob_headers = bob
    alice_item = _create(client, alice_headers, title_id=catalog_title_id("film", 949, "Heat"), rating=80)
    _create(client, bob_headers, title_id=catalog_title_id("film", 949, "Heat"), rating=70)
    r = client.delete(f"/media/{alice_item['id']}", headers=alice_headers)
    assert r.status_code == 204
    r = client.get("/media/ratings", params={"title_id": catalog_title_id("film", 949)}, headers=bob_headers)
    assert r.json() == {"average": 70, "count": 1}


def test_ratings_none_left_after_all_deleted(client, alice):
    _, headers = alice
    item = _create(client, headers, title_id=catalog_title_id("film", 949, "Heat"), rating=80)
    r = client.delete(f"/media/{item['id']}", headers=headers)
    assert r.status_code == 204
    r = client.get("/media/ratings", params={"title_id": catalog_title_id("film", 949)}, headers=headers)
    assert r.json() == {"average": None, "count": 0}


def test_status_revert_to_want_to_watch_clears_rating_and_watch_events(client, alice):
    # Reverting a film's status all the way back to "want to watch" is "this
    # was never watched" — matches the episode-level unmark rule. Without
    # this, the rating cache and the whole-item WatchEvent(s) stuck around,
    # so re-completing the film later showed a stale rating from a "watch"
    # that, per the status field at the time, never happened.
    _, headers = alice
    item = _create(client, headers, title_id=catalog_title_id("film", 949, "Heat"), status="completed", rating=80)

    r = client.patch(f"/media/{item['id']}", json={"status": "want_to_watch"}, headers=headers)
    assert r.status_code == 200
    assert r.json()["rating"] is None

    db = SessionLocal()
    try:
        remaining = (
            db.query(WatchEvent)
            .filter(WatchEvent.media_item_id == item["id"], WatchEvent.season.is_(None), WatchEvent.episode.is_(None))
            .count()
        )
        assert remaining == 0
    finally:
        db.close()

    # Re-completing afterward starts fresh — no stale rating resurfaces.
    r = client.patch(f"/media/{item['id']}", json={"status": "completed"}, headers=headers)
    assert r.json()["rating"] is None


def test_status_already_want_to_watch_does_not_clear_rating(client, alice):
    # An item can be rated directly while still want_to_watch (_write_rating's
    # defensive fallback creates a WatchEvent for it). Re-sending the same
    # "want_to_watch" status in an unrelated PATCH must not wipe that rating —
    # only an actual transition INTO want_to_watch from something else should.
    _, headers = alice
    item = _create(client, headers, title_id=catalog_title_id("film", 949, "Heat"), rating=80)
    assert item["status"] == "want_to_watch"

    r = client.patch(
        f"/media/{item['id']}", json={"status": "want_to_watch", "notes": "still want to watch"}, headers=headers
    )
    assert r.status_code == 200
    assert r.json()["rating"] == 80


# ---------- episode_ratings with existing title but no aggregate (line 441) ----------


def test_episode_ratings_title_exists_but_no_aggregate(client, alice):
    """title_id is found (title exists) but no EpisodeRatingAggregate row:
    returns the null sentinel, hitting line 441 in media.py."""
    _, headers = alice
    # Create a tv_show with a catalog title so it has a title id.
    _create(client, headers, media_type="tv_show", title_id=catalog_title_id("tv_show", 70523, "Heat"))
    # Ask for episode-ratings without ever rating any episode.
    r = client.get(
        "/media/episode-ratings",
        params={"title_id": catalog_title_id("tv_show", 70523), "season": 1, "episode": 1},
        headers=headers,
    )
    assert r.status_code == 200
    assert r.json() == {"average": None, "count": 0}
