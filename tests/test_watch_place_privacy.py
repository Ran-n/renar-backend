#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 10:48:33.020996
Revised: 2026/12/01 10:48:33.020996

Item 66: a watch's place and streaming service are private to the owner, and are removed with the
account. Other users' library, profile and feed never carry them."""

import pytest
from conftest import hard_delete

from renar_backend.database import SessionLocal
from renar_backend.models import EpisodeWatch, StreamingProvider

pytestmark = pytest.mark.regression

SERVICE = 8951


def _provider() -> None:
    db = SessionLocal()
    try:
        db.merge(StreamingProvider(id=SERVICE, name="Private Service", logo_path=None))
        db.commit()
    finally:
        db.close()


def _placed_show(client, headers) -> int:
    show = client.post(
        "/media", json={"media_type": "tv_show", "title": "Private Watch", "total_episodes": 2}, headers=headers
    ).json()
    client.put(f"/media/{show['id']}/episodes/1/1", json={"watched": True}, headers=headers)
    r = client.put(
        f"/media/{show['id']}/watch-place",
        json={"season": 1, "episode": 1, "place": "streaming", "provider_id": SERVICE},
        headers=headers,
    )
    assert r.status_code == 200, r.text
    return show["id"]


def test_other_users_library_profile_and_feed_never_show_the_place(client, alice, bob):
    alice_user, alice_headers = alice
    _, bob_headers = bob
    _provider()
    item_id = _placed_show(client, alice_headers)
    # the owner sees it
    own = client.get(f"/media/{item_id}/rewatch-events", params={"season": 1, "episode": 1}, headers=alice_headers)
    assert own.json()[0]["place"] == "streaming"
    # bob sees alice's library, profile and feed, and none of them carries a place or service
    media = client.get(f"/users/{alice_user['id']}/media", headers=bob_headers)
    assert media.status_code == 200, media.text
    profile = client.get(f"/users/{alice_user['id']}", headers=bob_headers)
    feed = client.get("/feed", headers=bob_headers)
    for response in (media, profile, feed):
        assert '"place"' not in response.text
        assert '"provider_id"' not in response.text
        assert "Private Service" not in response.text


def test_deleting_the_account_removes_its_watch_places_but_keeps_the_service(client, alice):
    alice_user, alice_headers = alice
    _provider()
    _placed_show(client, alice_headers)
    db = SessionLocal()
    try:
        assert db.query(EpisodeWatch).filter(EpisodeWatch.place.isnot(None)).count() >= 1
    finally:
        db.close()
    hard_delete(alice_user["id"])
    db = SessionLocal()
    try:
        left = db.query(EpisodeWatch).join(EpisodeWatch.item).filter(EpisodeWatch.item.has(user_id=alice_user["id"]))
        assert left.count() == 0
        assert db.get(StreamingProvider, SERVICE) is not None  # catalog data is shared, not the user's
    finally:
        db.close()
