#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/07/07 13:25:17.395578
Revised: 2026/12/14 03:35:48.593805

Media library: create, get, patch, relink to a catalog title and delete, plus ownership and sync events.
"""

import pytest
from _catalog_helpers import FILM, catalog_title_id
from _events_helpers import InlineLoop
from _media_helpers import _create

from renar_backend.database import SessionLocal
from renar_backend.models import EpisodeWatch, Notification, WatchEvent

pytestmark = pytest.mark.regression

FILM_501 = {**FILM, "id": 501, "title": "Lanterns", "runtime": 100, "poster_path": "/lanterns.jpg"}


# ---------- create ----------


def test_create_film(client, alice):
    _, headers = alice
    item = _create(client, headers, year=1995, rating=9, status="completed")
    assert item["title"] == "Heat"
    assert item["year"] == 1995
    assert item["rating"] == 9
    assert item["status"] == "completed"


def test_create_duplicate_title_conflicts(client, alice):
    _, headers = alice
    _create(client, headers)
    r = client.post("/media", json={"media_type": "film", "title": "Heat"}, headers=headers)
    assert r.status_code == 409


def test_same_title_allowed_for_other_user(client, alice, bob):
    _, alice_headers = alice
    _, bob_headers = bob
    _create(client, alice_headers)
    _create(client, bob_headers)


def test_create_requires_auth(client):
    r = client.post("/media", json={"media_type": "film", "title": "Heat"})
    assert r.status_code == 401


def test_create_invalid_rating_rejected(client, alice):
    _, headers = alice
    r = client.post("/media", json={"media_type": "film", "title": "Heat", "rating": 101}, headers=headers)
    assert r.status_code == 422


def test_create_empty_title_rejected(client, alice):
    _, headers = alice
    r = client.post("/media", json={"media_type": "film", "title": ""}, headers=headers)
    assert r.status_code == 422


def test_create_unknown_media_type_rejected(client, alice):
    _, headers = alice
    r = client.post("/media", json={"media_type": "vinyl", "title": "Heat"}, headers=headers)
    assert r.status_code == 422


# ---------- get / patch / ownership ----------


def test_get_item(client, alice):
    _, headers = alice
    item = _create(client, headers)
    r = client.get(f"/media/{item['id']}", headers=headers)
    assert r.status_code == 200
    assert r.json()["title"] == "Heat"


def test_get_missing_item_not_found(client, alice):
    _, headers = alice
    assert client.get("/media/9999", headers=headers).status_code == 404


def test_get_other_users_item_not_found(client, alice, bob):
    _, alice_headers = alice
    _, bob_headers = bob
    item = _create(client, alice_headers)
    assert client.get(f"/media/{item['id']}", headers=bob_headers).status_code == 404


def test_patch_updates_fields(client, alice):
    _, headers = alice
    item = _create(client, headers)
    r = client.patch(
        f"/media/{item['id']}",
        json={"rating": 8, "status": "completed", "is_favorite": True},
        headers=headers,
    )
    assert r.status_code == 200
    body = r.json()
    assert (body["rating"], body["status"], body["is_favorite"]) == (8, "completed", True)


def test_patch_film_rejects_tv_only_fields(client, alice):
    _, headers = alice
    item = _create(client, headers)
    r = client.patch(f"/media/{item['id']}", json={"episodes_watched": 1}, headers=headers)
    assert r.status_code == 422
    r = client.patch(f"/media/{item['id']}", json={"current_season": 1, "current_episode": 2}, headers=headers)
    assert r.status_code == 422


def test_patch_other_users_item_not_found(client, alice, bob):
    _, alice_headers = alice
    _, bob_headers = bob
    item = _create(client, alice_headers)
    r = client.patch(f"/media/{item['id']}", json={"rating": 1}, headers=bob_headers)
    assert r.status_code == 404


# ---------- relink (title_id) ----------


def test_patch_relink_fetches_and_backfills_the_catalog_title(client, alice, fake_tmdb):
    _, headers = alice
    item = _create(client, headers, title="Lanterns")  # no catalog match: unmatched, as an import would leave it
    fake_tmdb.record_film(501, FILM_501)
    picked = catalog_title_id("film", 501, "Lanterns")  # a stub: a search answer named it, no details yet
    r = client.patch(f"/media/{item['id']}", json={"title_id": picked}, headers=headers)
    assert r.status_code == 200, r.text
    body = r.json()
    assert body["title_id"] == picked
    assert body["poster_url"] == f"/images/titles/{picked}/poster?size=w342"
    assert body["runtime_minutes"] == 100


def test_patch_relink_reuses_existing_title_without_tmdb_fetch(client, alice, bob):
    _, alice_headers = alice
    _, bob_headers = bob
    tracked = _create(
        client,
        bob_headers,
        title="No One Could Live Here",
        title_id=catalog_title_id("film", 501, "No One Could Live Here"),
    )
    unmatched = _create(client, alice_headers, title="Aqui no hay quien viva")

    r = client.patch(f"/media/{unmatched['id']}", json={"title_id": tracked["title_id"]}, headers=alice_headers)
    assert r.status_code == 200, r.text
    assert r.json()["title_id"] == tracked["title_id"]


def test_patch_relink_conflicts_with_existing_duplicate(client, alice):
    _, headers = alice
    tracked = _create(
        client,
        headers,
        title="No One Could Live Here",
        title_id=catalog_title_id("film", 501, "No One Could Live Here"),
    )
    unmatched = _create(client, headers, title="Aqui no hay quien viva")

    r = client.patch(f"/media/{unmatched['id']}", json={"title_id": tracked["title_id"]}, headers=headers)
    assert r.status_code == 409
    assert "No One Could Live Here" in r.json()["detail"]


def test_patch_relink_already_linked_entry_rejected(client, alice):
    _, headers = alice
    item = _create(client, headers, title_id=catalog_title_id("film", 501, "Heat"))
    r = client.patch(f"/media/{item['id']}", json={"title_id": catalog_title_id("film", 999, "Other")}, headers=headers)
    assert r.status_code == 422


# ---------- delete ----------


def test_delete_removes_item_and_history(client, alice):
    user, headers = alice
    item = _create(client, headers, media_type="tv_show", title="Dark")
    client.put(f"/media/{item['id']}/episodes/1/1", json={"watched": True}, headers=headers)
    client.post(f"/media/{item['id']}/rewatch", json={"season": 1, "episode": 1}, headers=headers)
    db = SessionLocal()
    try:
        db.add(
            Notification(
                user_id=user["id"],
                media_item_id=item["id"],
                title="New episode: Dark",
                body="S01E02",
            )
        )
        db.commit()
    finally:
        db.close()

    assert client.delete(f"/media/{item['id']}", headers=headers).status_code == 204
    assert client.get(f"/media/{item['id']}", headers=headers).status_code == 404

    db = SessionLocal()
    try:
        assert db.query(EpisodeWatch).count() == 0
        assert db.query(WatchEvent).count() == 0
        assert db.query(Notification).count() == 0
    finally:
        db.close()


def test_delete_other_users_item_not_found(client, alice, bob):
    _, alice_headers = alice
    _, bob_headers = bob
    item = _create(client, alice_headers)
    assert client.delete(f"/media/{item['id']}", headers=bob_headers).status_code == 404
    assert client.get(f"/media/{item['id']}", headers=alice_headers).status_code == 200


# ---------- multi-session sync (events.publish fanout) ----------


def test_create_update_delete_episode_publish_library_changed(client, alice):
    """Every library-mutating endpoint should fan out `library_changed` to the
    user's other open sessions (see events.py/routers/events.py) so a second
    tab picks up the change without waiting on its own next navigation."""
    from renar_backend import events

    user, headers = alice
    queue = events.subscribe(user["id"], InlineLoop())
    try:
        item = _create(client, headers, media_type="tv_show", title="Dark")
        assert queue.get_nowait() == "library_changed"

        client.patch(f"/media/{item['id']}", json={"is_favorite": True}, headers=headers)
        assert queue.get_nowait() == "library_changed"

        client.put(f"/media/{item['id']}/episodes/1/1", json={"watched": True}, headers=headers)
        assert queue.get_nowait() == "library_changed"

        client.delete(f"/media/{item['id']}", headers=headers)
        assert queue.get_nowait() == "library_changed"
    finally:
        events.unsubscribe(user["id"], queue)


# ---------- tmdb_id=null in PATCH (branch 575->582) ----------


def test_patch_media_title_id_null_is_refused(client, alice):
    """title_id=null used to be ignored (200, the other fields saved). It is refused with 422,
    and the entry, notes included, stays as it was (test_media_refusals covers the rest)."""
    _, headers = alice
    item = _create(client, headers, title="Dark", media_type="tv_show")
    r = client.patch(f"/media/{item['id']}", json={"title_id": None, "notes": "x"}, headers=headers)
    assert r.status_code == 422
    assert client.get(f"/media/{item['id']}", headers=headers).json()["notes"] is None
