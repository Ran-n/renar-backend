#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 10:22:24.092960
Revised: 2026/12/07 15:39:19.723536

Item 66: where each watch happened: the place of an episode's first watch, a film's
newest watch and one watch-through; copying from the newest watch that has one; refusals."""

import pytest

from renar_backend.database import SessionLocal
from renar_backend.models import StreamingProvider

pytestmark = pytest.mark.regression

PLACES = ["cinema", "tv", "disc", "file", "other"]


def _provider(provider_id: int, name: str = "Streamer") -> int:
    db = SessionLocal()
    try:
        db.merge(StreamingProvider(id=provider_id, name=name, logo_path=None))
        db.commit()
    finally:
        db.close()
    return provider_id


def _show(client, headers, total: int = 3) -> dict:
    r = client.post(
        "/media", json={"media_type": "tv_show", "title": "Placed", "total_episodes": total}, headers=headers
    )
    assert r.status_code == 201, r.text
    return r.json()


def _film(client, headers, status: str = "want_to_watch") -> dict:
    r = client.post("/media", json={"media_type": "film", "title": "Placed Film", "status": status}, headers=headers)
    assert r.status_code == 201, r.text
    return r.json()


def _put_watch(client, headers, item_id: int, *, episode: int) -> None:
    r = client.put(f"/media/{item_id}/episodes/1/{episode}", json={"watched": True}, headers=headers)
    assert r.status_code == 200, r.text


def _place_episode(client, headers, item_id: int, *, body: dict) -> None:
    """Place episode 1 of season 1."""
    r = client.put(f"/media/{item_id}/watch-place", json={"season": 1, "episode": 1, **body}, headers=headers)
    assert r.status_code == 200, r.text


def _places(client, headers, item_id: int, *, episode: int) -> list[tuple[str | None, int | None]]:
    rows = client.get(f"/media/{item_id}/rewatch-events", params={"season": 1, "episode": episode}, headers=headers)
    assert rows.status_code == 200, rows.text
    return [(row["place"], row["provider_id"]) for row in rows.json()]


def test_marking_an_episode_copies_the_newest_place_of_the_entry(client, alice):
    _, headers = alice
    show = _show(client, headers)
    service = _provider(8601, "Streaming One")
    _put_watch(client, headers, show["id"], episode=1)
    _place_episode(client, headers, show["id"], body={"place": "streaming", "provider_id": service})
    _put_watch(client, headers, show["id"], episode=2)
    assert _places(client, headers, show["id"], episode=2) == [("streaming", service)]


def test_a_cleared_place_is_not_inherited(client, alice):
    _, headers = alice
    show = _show(client, headers)
    _put_watch(client, headers, show["id"], episode=1)
    _place_episode(client, headers, show["id"], body={"place": "cinema"})
    _place_episode(client, headers, show["id"], body={"place": None})
    _put_watch(client, headers, show["id"], episode=2)
    assert _places(client, headers, show["id"], episode=2) == [(None, None)]


def test_a_bulk_mark_copies_the_place_to_every_new_episode(client, alice):
    _, headers = alice
    show = _show(client, headers)
    _put_watch(client, headers, show["id"], episode=1)
    _place_episode(client, headers, show["id"], body={"place": "cinema"})
    r = client.post(f"/media/{show['id']}/episodes/bulk", json={"season": 1, "episodes": [2, 3]}, headers=headers)
    assert r.status_code == 200, r.text
    assert _places(client, headers, show["id"], episode=2) == [("cinema", None)]
    assert _places(client, headers, show["id"], episode=3) == [("cinema", None)]


def test_a_new_film_watch_starts_empty_and_a_rewatch_copies_the_newest_place(client, alice):
    _, headers = alice
    film = _film(client, headers, status="completed")
    events = client.get(f"/media/{film['id']}/rewatch-events", headers=headers).json()
    assert [e["place"] for e in events] == [None]
    r = client.put(f"/media/{film['id']}/watch-place", json={"place": "disc"}, headers=headers)
    assert r.status_code == 200, r.text
    assert client.post(f"/media/{film['id']}/rewatch", json={}, headers=headers).status_code == 200
    events = client.get(f"/media/{film['id']}/rewatch-events", headers=headers).json()
    assert [e["place"] for e in events] == ["disc", "disc"]  # the rewatch copied the newest place


@pytest.mark.parametrize("place", PLACES)
def test_every_place_is_stored_without_a_service(client, alice, place):
    _, headers = alice
    film = _film(client, headers, status="completed")
    r = client.put(f"/media/{film['id']}/watch-place", json={"place": place}, headers=headers)
    assert r.status_code == 200, r.text
    assert client.get(f"/media/{film['id']}/rewatch-events", headers=headers).json()[0]["place"] == place


def test_a_streaming_place_names_its_service_and_nothing_else_may(client, alice):
    _, headers = alice
    film = _film(client, headers, status="completed")
    url = f"/media/{film['id']}/watch-place"
    assert client.put(url, json={"place": "streaming"}, headers=headers).status_code == 422
    assert client.put(url, json={"place": "cinema", "provider_id": 8602}, headers=headers).status_code == 422
    unknown = client.put(url, json={"place": "streaming", "provider_id": 999999}, headers=headers)
    assert unknown.status_code == 422
    assert "Unknown streaming service" in unknown.text


def test_a_show_needs_an_episode_and_an_unwatched_one_is_not_found(client, alice):
    _, headers = alice
    show = _show(client, headers)
    url = f"/media/{show['id']}/watch-place"
    assert client.put(url, json={"place": "tv"}, headers=headers).status_code == 422
    assert client.put(url, json={"season": 1, "episode": 1, "place": "tv"}, headers=headers).status_code == 404
    film = _film(client, headers)
    assert client.put(f"/media/{film['id']}/watch-place", json={"place": "tv"}, headers=headers).status_code == 404


def test_only_the_owner_can_place_a_watch(client, alice, bob):
    _, alice_headers = alice
    _, bob_headers = bob
    film = _film(client, alice_headers, status="completed")
    r = client.put(f"/media/{film['id']}/watch-place", json={"place": "disc"}, headers=bob_headers)
    assert r.status_code == 404
    assert client.get(f"/media/{film['id']}/rewatch-events", headers=alice_headers).json()[0]["place"] is None


def test_signed_out_is_refused(client, alice):
    _, headers = alice
    film = _film(client, headers, status="completed")
    assert client.put(f"/media/{film['id']}/watch-place", json={"place": "disc"}).status_code == 401


def test_a_rewatch_event_takes_its_own_place_and_a_missing_one_is_not_found(client, alice):
    _, headers = alice
    show = _show(client, headers)
    _put_watch(client, headers, show["id"], episode=1)
    assert (
        client.post(f"/media/{show['id']}/rewatch", json={"season": 1, "episode": 1}, headers=headers).status_code
        == 200
    )
    events = client.get(
        f"/media/{show['id']}/rewatch-events", params={"season": 1, "episode": 1}, headers=headers
    ).json()
    newest, first = events[0]["id"], events[1]["id"]
    service = _provider(8603, "Streaming Two")
    r = client.put(
        f"/media/{show['id']}/rewatch-events/{newest}/place",
        json={"place": "streaming", "provider_id": service},
        headers=headers,
    )
    assert r.status_code == 200, r.text
    assert _places(client, headers, show["id"], episode=1) == [("streaming", service), (None, None)]
    assert first != newest
    missing = client.put(f"/media/{show['id']}/rewatch-events/999999/place", json={"place": "other"}, headers=headers)
    assert missing.status_code == 404


def test_the_episode_list_shows_the_first_watch_place(client, alice):
    _, headers = alice
    show = _show(client, headers)
    _put_watch(client, headers, show["id"], episode=1)
    _place_episode(client, headers, show["id"], body={"place": "file"})
    listed = client.get(f"/media/{show['id']}/episodes", headers=headers).json()
    watched = [w for w in listed["watched"] if w["episode"] == 1]
    assert watched[0]["place"] == "file"
    assert watched[0]["provider_id"] is None


def test_the_diary_shows_the_place_and_the_service_of_each_watch(client, alice):
    _, headers = alice
    show = _show(client, headers)
    service = _provider(8604, "Diary Service")
    _put_watch(client, headers, show["id"], episode=1)
    _place_episode(client, headers, show["id"], body={"place": "streaming", "provider_id": service})
    diary = client.get("/diary", headers=headers)
    assert diary.status_code == 200, diary.text
    entry = next(row for row in diary.json() if row["season"] == 1 and row["episode"] == 1)
    assert (entry["place"], entry["provider_id"]) == ("streaming", service)
