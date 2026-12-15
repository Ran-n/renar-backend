#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/07/07 13:25:17.681273
Revised: 2026/12/15 10:08:45.038651

Social graph: search, public profiles, follow/unfollow, feed.
"""

import logging

import pytest
from _query_count import recorded_queries
from _race_helpers import commit_elsewhere, fail_commit_adding, hide_selects, integrity_error
from sqlalchemy.exc import IntegrityError

from renar_backend.database import RequestSessionLocal, SessionLocal
from renar_backend.models import Episode, Follow, LibraryEntry


def test_search_finds_others_but_not_self(client, alice, bob):
    _, headers = alice
    results = client.get("/users/search", params={"q": "b"}, headers=headers).json()
    assert [u["username"] for u in results] == ["bob"]
    results = client.get("/users/search", params={"q": "alice"}, headers=headers).json()
    assert results == []


def test_search_lists_the_closest_names_first_in_a_stable_order(client, alice, make_user):
    _, headers = alice
    for name in ("robert", "bob", "rob", "bobby"):
        make_user(name)
    results = client.get("/users/search", params={"q": "ob"}, headers=headers).json()
    assert [u["username"] for u in results] == ["bob", "rob", "bobby", "robert"]


def test_search_requires_query(client, alice):
    _, headers = alice
    assert client.get("/users/search", headers=headers).status_code == 422


def test_get_user_public_profile(client, alice, bob):
    _, headers = alice
    bob_user, _ = bob
    r = client.get(f"/users/{bob_user['id']}", headers=headers)
    assert r.status_code == 200
    body = r.json()
    assert body["username"] == "bob"
    assert body["is_me"] is False
    assert body["is_following"] is False
    assert "email" not in body  # public profile must not leak the email


def test_get_missing_user_not_found(client, alice):
    _, headers = alice
    assert client.get("/users/9999", headers=headers).status_code == 404


def test_public_profile_shows_total_watch_minutes(client, alice, bob):
    _, headers = alice
    bob_user, bob_headers = bob
    client.post(
        "/media",
        json={"media_type": "film", "title": "Alien", "runtime_minutes": 117, "status": "completed"},
        headers=bob_headers,
    )
    profile = client.get(f"/users/{bob_user['id']}", headers=headers).json()
    assert profile["total_watch_minutes"] == 117


def test_follow_unfollow_roundtrip(client, alice, bob):
    _, headers = alice
    bob_user, bob_headers = bob

    assert client.post(f"/users/{bob_user['id']}/follow", headers=headers).status_code == 204
    profile = client.get(f"/users/{bob_user['id']}", headers=headers).json()
    assert profile["is_following"] is True
    assert profile["followers"] == 1

    followers = client.get(f"/users/{bob_user['id']}/followers", headers=bob_headers).json()
    assert [u["username"] for u in followers] == ["alice"]

    assert client.delete(f"/users/{bob_user['id']}/follow", headers=headers).status_code == 204
    profile = client.get(f"/users/{bob_user['id']}", headers=headers).json()
    assert profile["is_following"] is False
    assert profile["followers"] == 0


def test_follow_race_with_an_existing_follow_counts_as_done(client, alice, bob, caplog):
    """Regression: any IntegrityError on the follow insert used to count as the
    duplicate. Here the check missed a follow another request had just committed:
    that duplicate is the outcome asked for, so the answer is the same 204, and the
    race is logged at info (it was silent)."""
    alice_user, headers = alice
    bob_user, _ = bob
    commit_elsewhere(Follow(follower_id=alice_user["id"], followed_id=bob_user["id"]))
    stop_hiding = hide_selects(RequestSessionLocal, Follow, times=1)
    caplog.set_level(logging.INFO, logger="renar_backend.routers.social")
    try:
        r = client.post(f"/users/{bob_user['id']}/follow", headers=headers)
    finally:
        stop_hiding()
    assert r.status_code == 204
    assert [rec.levelno for rec in caplog.records if "concurrent follow" in rec.getMessage()] == [logging.INFO]


def test_follow_failure_that_is_not_a_duplicate_surfaces(client, alice, bob):
    """Regression: a constraint failure other than the follow pair's unique key was
    treated as a duplicate. It is an error: the request fails and no follow exists."""
    alice_user, headers = alice
    bob_user, _ = bob
    with fail_commit_adding(Follow, integrity_error()), pytest.raises(IntegrityError):
        client.post(f"/users/{bob_user['id']}/follow", headers=headers)
    db = SessionLocal()
    try:
        assert db.query(Follow).filter(Follow.follower_id == alice_user["id"]).count() == 0
    finally:
        db.close()


def test_follow_is_idempotent(client, alice, bob):
    _, headers = alice
    bob_user, _ = bob
    client.post(f"/users/{bob_user['id']}/follow", headers=headers)
    client.post(f"/users/{bob_user['id']}/follow", headers=headers)
    assert client.get(f"/users/{bob_user['id']}", headers=headers).json()["followers"] == 1


def test_follow_self_rejected(client, alice):
    user, headers = alice
    assert client.post(f"/users/{user['id']}/follow", headers=headers).status_code == 400


def test_follow_missing_user_not_found(client, alice):
    _, headers = alice
    assert client.post("/users/9999/follow", headers=headers).status_code == 404


def test_following_list(client, alice, bob):
    alice_user, headers = alice
    bob_user, _ = bob
    client.post(f"/users/{bob_user['id']}/follow", headers=headers)
    following = client.get(f"/users/{alice_user['id']}/following", headers=headers).json()
    assert [u["username"] for u in following] == ["bob"]


def test_following_list_paginated(client, alice, make_user):
    alice_user, headers = alice
    followed = [make_user(f"followed{i}")[0] for i in range(3)]
    for user in followed:
        client.post(f"/users/{user['id']}/follow", headers=headers)

    # newest-followed first (created_at desc), so page order is reversed
    page1 = client.get(f"/users/{alice_user['id']}/following", params={"limit": 2, "offset": 0}, headers=headers).json()
    page2 = client.get(f"/users/{alice_user['id']}/following", params={"limit": 2, "offset": 2}, headers=headers).json()
    assert [u["username"] for u in page1] == ["followed2", "followed1"]
    assert [u["username"] for u in page2] == ["followed0"]

    unpaginated = client.get(f"/users/{alice_user['id']}/following", headers=headers).json()
    assert len(unpaginated) == 3


def test_followers_list_paginated(client, bob, make_user):
    bob_user, _ = bob
    followers = [make_user(f"follower{i}") for i in range(3)]
    for _, hdrs in followers:
        client.post(f"/users/{bob_user['id']}/follow", headers=hdrs)

    page1 = client.get(f"/users/{bob_user['id']}/followers", params={"limit": 2, "offset": 0}, headers=hdrs).json()
    page2 = client.get(f"/users/{bob_user['id']}/followers", params={"limit": 2, "offset": 2}, headers=hdrs).json()
    assert [u["username"] for u in page1] == ["follower2", "follower1"]
    assert [u["username"] for u in page2] == ["follower0"]


def test_following_list_default_limit(client, alice, make_user):
    alice_user, headers = alice
    followed = [make_user(f"followed{i}")[0] for i in range(65)]
    for user in followed:
        client.post(f"/users/{user['id']}/follow", headers=headers)

    capped = client.get(f"/users/{alice_user['id']}/following", headers=headers).json()
    assert len(capped) == 60  # default page size when `limit` is omitted

    page2 = client.get(f"/users/{alice_user['id']}/following", params={"offset": 60}, headers=headers).json()
    assert len(page2) == 5


def test_followers_list_default_limit(client, bob, make_user):
    bob_user, _ = bob
    followers = [make_user(f"follower{i}") for i in range(65)]
    for _, hdrs in followers:
        client.post(f"/users/{bob_user['id']}/follow", headers=hdrs)

    capped = client.get(f"/users/{bob_user['id']}/followers", headers=hdrs).json()
    assert len(capped) == 60  # default page size when `limit` is omitted

    page2 = client.get(f"/users/{bob_user['id']}/followers", params={"offset": 60}, headers=hdrs).json()
    assert len(page2) == 5


def test_user_media_is_visible_to_others(client, alice, bob):
    _, headers = alice
    bob_user, bob_headers = bob
    client.post("/media", json={"media_type": "film", "title": "Alien"}, headers=bob_headers)
    items = client.get(f"/users/{bob_user['id']}/media", headers=headers).json()
    assert [i["title"] for i in items] == ["Alien"]


def test_user_media_hides_notes_and_link_from_other_users(client, alice, bob):
    """Another user's entries come back with notes and url blanked; the owner
    still sees both (owner-only fields, GDPR art. 25)."""
    _, headers = alice
    bob_user, bob_headers = bob
    client.post(
        "/media",
        json={
            "media_type": "film",
            "title": "Alien",
            "status": "completed",
            "rating": 80,
            "notes": "watched with my sister",
            "url": "https://example.com/my-copy",
        },
        headers=bob_headers,
    )
    theirs = client.get(f"/users/{bob_user['id']}/media", headers=headers).json()
    assert theirs[0]["notes"] is None
    assert theirs[0]["url"] is None
    assert theirs[0]["status"] == "completed"
    assert theirs[0]["rating"] == 80
    own = client.get(f"/users/{bob_user['id']}/media", headers=bob_headers).json()
    assert own[0]["notes"] == "watched with my sister"
    assert own[0]["url"] == "https://example.com/my-copy"


def test_user_media_of_a_blocking_user_is_404(client, alice, bob):
    _, headers = alice
    bob_user, bob_headers = bob
    alice_id = client.get("/auth/me", headers=headers).json()["id"]
    assert client.post(f"/users/{alice_id}/block", headers=bob_headers).status_code in (200, 201, 204)
    assert client.get(f"/users/{bob_user['id']}/media", headers=headers).status_code == 404


def test_feed_empty_without_follows(client, alice):
    _, headers = alice
    assert client.get("/feed", headers=headers).json() == []


def test_feed_shows_followed_users_activity(client, alice, bob):
    _, headers = alice
    bob_user, bob_headers = bob
    client.post(f"/users/{bob_user['id']}/follow", headers=headers)
    client.post(
        "/media",
        json={"media_type": "film", "title": "Alien", "status": "completed", "rating": 10},
        headers=bob_headers,
    )
    feed = client.get("/feed", headers=headers).json()
    assert len(feed) == 1
    entry = feed[0]
    assert entry["username"] == "bob"
    assert entry["title"] == "Alien"
    assert entry["status"] == "completed"


def test_social_endpoints_require_auth(client):
    assert client.get("/feed").status_code == 401
    assert client.get("/users/search", params={"q": "a"}).status_code == 401


def test_unfollow_someone_not_followed_is_a_noop(client, alice, bob):
    """DELETE /users/{id}/follow when not following is a silent no-op (204).
    Covers social.py unfollow_user's `if follow:` False branch (line 199->exit)."""
    _, headers = alice
    bob_user, _ = bob
    # Never followed bob — unfollow must succeed without error
    r = client.delete(f"/users/{bob_user['id']}/follow", headers=headers)
    assert r.status_code == 204


def test_following_list_limit_bounds(client, alice, bob):
    """limit must be 1..500; out-of-range values are rejected with 422."""
    alice_user, headers = alice
    # zero is below ge=1
    assert client.get(f"/users/{alice_user['id']}/following", params={"limit": 0}, headers=headers).status_code == 422
    # 501 is above le=500
    assert client.get(f"/users/{alice_user['id']}/following", params={"limit": 501}, headers=headers).status_code == 422
    # negative offset is below ge=0
    assert client.get(f"/users/{alice_user['id']}/following", params={"offset": -1}, headers=headers).status_code == 422
    # boundary values are accepted
    assert client.get(f"/users/{alice_user['id']}/following", params={"limit": 1}, headers=headers).status_code == 200
    assert client.get(f"/users/{alice_user['id']}/following", params={"limit": 500}, headers=headers).status_code == 200


def test_followers_list_limit_bounds(client, bob):
    """limit must be 1..500 for the followers endpoint too."""
    bob_user, headers = bob
    assert client.get(f"/users/{bob_user['id']}/followers", params={"limit": 0}, headers=headers).status_code == 422
    assert client.get(f"/users/{bob_user['id']}/followers", params={"limit": 501}, headers=headers).status_code == 422
    assert client.get(f"/users/{bob_user['id']}/followers", params={"offset": -1}, headers=headers).status_code == 422
    assert client.get(f"/users/{bob_user['id']}/followers", params={"limit": 1}, headers=headers).status_code == 200
    assert client.get(f"/users/{bob_user['id']}/followers", params={"limit": 500}, headers=headers).status_code == 200


def test_user_media_query_count_does_not_grow_with_the_library(client, alice, bob):
    _, headers = alice
    bob_user, bob_headers = bob

    def add_show(n: int) -> None:
        body = {"media_type": "tv_show", "title": f"Show {n}", "tmdb_id": 1000 + n, "status": "watching"}
        show = client.post("/media", json=body, headers=bob_headers).json()
        with SessionLocal() as db:
            entry = db.get(LibraryEntry, show["id"])
            entry.current_season, entry.current_episode, entry.episodes_watched = 1, 1, 1
            db.add_all(Episode(title_id=entry.title_id, season=1, episode_number=e, name=f"E{e}") for e in (1, 2))
            db.commit()

    def queries() -> int:
        with recorded_queries() as seen:
            r = client.get(f"/users/{bob_user['id']}/media", headers=headers)
        assert r.status_code == 200
        assert {e["current_episode_name"] for e in r.json()} == {"E1"}
        return len(seen)

    add_show(1)
    queries()  # the first request may also fill per-process caches
    one = queries()
    for n in range(2, 6):
        add_show(n)
    assert queries() == one


def test_feed_and_user_media_page_with_offset(client, alice, bob, monkeypatch):
    from renar_backend.routers import social as social_router

    monkeypatch.setattr(social_router, "FEED_PAGE_SIZE", 2)
    monkeypatch.setattr(social_router, "USER_MEDIA_PAGE_SIZE", 2)
    _, headers = alice
    bob_user, bob_headers = bob
    client.post(f"/users/{bob_user['id']}/follow", headers=headers)
    for name in ("Alien", "Aliens", "Alien 3"):
        payload = {"media_type": "film", "title": name, "status": "completed"}
        assert client.post("/media", json=payload, headers=bob_headers).status_code in (200, 201)
    feed = [e["title"] for off in (0, 2) for e in client.get("/feed", params={"offset": off}, headers=headers).json()]
    media_pages = (
        client.get(f"/users/{bob_user['id']}/media", params={"offset": off}, headers=headers) for off in (0, 2)
    )
    media = [e["title"] for page in media_pages for e in page.json()]
    assert sorted(feed) == sorted(media) == ["Alien", "Alien 3", "Aliens"]


def test_watch_minutes_at_the_input_limits_do_not_overflow(client, alice, bob):
    """Episodes x runtime at the schema maximums is 10**10, past INT32: the
    per-profile watch-minutes batch must compute it in BIGINT, not overflow."""
    _, headers = alice
    bob_user, bob_headers = bob
    created = client.post(
        "/media",
        json={
            "media_type": "tv_show",
            "title": "Endless Show",
            "runtime_minutes": 100_000,
            "total_episodes": 100_000,
            "status": "watching",
            "episodes_watched": 100_000,
        },
        headers=bob_headers,
    )
    assert created.status_code == 201, created.text
    assert client.post(f"/users/{bob_user['id']}/follow", headers=headers).status_code == 204

    profile = client.get(f"/users/{bob_user['id']}", headers=headers)
    assert profile.status_code == 200
    assert profile.json()["total_watch_minutes"] == 100_000 * 100_000
    followers = client.get(f"/users/{bob_user['id']}/followers", headers=bob_headers)
    assert followers.status_code == 200
    assert [u["username"] for u in followers.json()] == ["alice"]
