#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 10:22:24.092960
Revised: 2026/12/20 17:56:56.612265

Item 66: where each watch happened: the place of an episode's first watch, a film's
newest watch and one watch-through; copying from the newest watch that has one; refusals."""

import pytest

from renar_backend.database import SessionLocal
from renar_backend.models import StreamingProvider
from renar_backend.tmdb import watch_providers
from renar_backend.tmdb.own_services import OWN_SERVICES

pytestmark = pytest.mark.regression

SCREENS = ["tv", "computer", "tablet", "phone", "cinema"]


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
    return [(row["screen"], row["provider_id"]) for row in rows.json()]


def test_marking_an_episode_copies_the_newest_place_of_the_entry(client, alice):
    _, headers = alice
    show = _show(client, headers)
    service = _provider(8601, "Streaming One")
    _put_watch(client, headers, show["id"], episode=1)
    _place_episode(client, headers, show["id"], body={"screen": "tv", "provider_id": service})
    _put_watch(client, headers, show["id"], episode=2)
    assert _places(client, headers, show["id"], episode=2) == [("tv", service)]


def test_a_cleared_place_is_not_inherited(client, alice):
    _, headers = alice
    show = _show(client, headers)
    _put_watch(client, headers, show["id"], episode=1)
    _place_episode(client, headers, show["id"], body={"screen": "cinema"})
    _place_episode(client, headers, show["id"], body={"screen": None, "provider_id": None})
    _put_watch(client, headers, show["id"], episode=2)
    assert _places(client, headers, show["id"], episode=2) == [(None, None)]


def test_a_bulk_mark_copies_the_place_to_every_new_episode(client, alice):
    _, headers = alice
    show = _show(client, headers)
    _put_watch(client, headers, show["id"], episode=1)
    _place_episode(client, headers, show["id"], body={"screen": "cinema"})
    r = client.post(f"/media/{show['id']}/episodes/bulk", json={"season": 1, "episodes": [2, 3]}, headers=headers)
    assert r.status_code == 200, r.text
    assert _places(client, headers, show["id"], episode=2) == [("cinema", None)]
    assert _places(client, headers, show["id"], episode=3) == [("cinema", None)]


def test_a_new_film_watch_starts_empty_and_a_rewatch_copies_the_newest_place(client, alice):
    _, headers = alice
    film = _film(client, headers, status="completed")
    events = client.get(f"/media/{film['id']}/rewatch-events", headers=headers).json()
    assert [e["screen"] for e in events] == [None]
    r = client.put(f"/media/{film['id']}/watch-place", json={"screen": "phone"}, headers=headers)
    assert r.status_code == 200, r.text
    assert client.post(f"/media/{film['id']}/rewatch", json={}, headers=headers).status_code == 200
    events = client.get(f"/media/{film['id']}/rewatch-events", headers=headers).json()
    assert [e["screen"] for e in events] == ["phone", "phone"]  # the rewatch copied the newest place


@pytest.mark.parametrize("screen", SCREENS)
def test_every_screen_is_stored_without_a_platform(client, alice, screen):
    _, headers = alice
    film = _film(client, headers, status="completed")
    r = client.put(f"/media/{film['id']}/watch-place", json={"screen": screen}, headers=headers)
    assert r.status_code == 200, r.text
    assert client.get(f"/media/{film['id']}/rewatch-events", headers=headers).json()[0]["screen"] == screen


def _film_place(client, headers, film_id: int) -> tuple[str | None, int | None]:
    event = client.get(f"/media/{film_id}/rewatch-events", headers=headers).json()[0]
    return event["screen"], event["provider_id"]


def test_the_screen_and_the_platform_are_set_together_or_alone(client, alice):
    """Regression: a watch was either on a TV or on a service, never Prime Video on the TV."""
    _, headers = alice
    film = _film(client, headers, status="completed")
    service = _provider(8602)
    for body, stored in [
        ({"screen": "tv", "provider_id": service}, ("tv", service)),
        ({"provider_id": service}, (None, service)),
        ({"screen": "tablet"}, ("tablet", None)),
        ({}, (None, None)),
    ]:
        r = client.put(f"/media/{film['id']}/watch-place", json=body, headers=headers)
        assert r.status_code == 200, r.text
        assert _film_place(client, headers, film["id"]) == stored


@pytest.mark.parametrize("own", OWN_SERVICES, ids=lambda own: own.mark)
def test_our_own_platforms_are_stored_under_our_name_without_asking_tmdb(client, alice, monkeypatch, own):
    monkeypatch.setattr(watch_providers, "_cached", None)
    monkeypatch.setattr(watch_providers, "tmdb_get", lambda *a, **k: pytest.fail("TMDB was asked"))
    _, headers = alice
    film = _film(client, headers, status="completed")
    r = client.put(f"/media/{film['id']}/watch-place", json={"provider_id": own.id}, headers=headers)
    assert r.status_code == 200, r.text
    with SessionLocal() as db:
        assert db.get(StreamingProvider, own.id).name == own.name


def test_an_unknown_screen_platform_or_field_is_refused_and_changes_nothing(client, alice):
    _, headers = alice
    film = _film(client, headers, status="completed")
    url = f"/media/{film['id']}/watch-place"
    assert client.put(url, json={"screen": "cinema"}, headers=headers).status_code == 200
    assert client.put(url, json={"screen": "disc"}, headers=headers).status_code == 422
    unknown = client.put(url, json={"screen": "tv", "provider_id": 999999}, headers=headers)
    assert unknown.status_code == 422
    assert "Unknown streaming service" in unknown.text
    # an app from before the split: its "place" must not read as "clear both"
    assert client.put(url, json={"place": "tv", "provider_id": None}, headers=headers).status_code == 422
    assert _film_place(client, headers, film["id"]) == ("cinema", None)


def test_a_platform_without_a_screen_is_inherited_too(client, alice):
    _, headers = alice
    show = _show(client, headers)
    service = _provider(8605)
    _put_watch(client, headers, show["id"], episode=1)
    _place_episode(client, headers, show["id"], body={"provider_id": service})
    _put_watch(client, headers, show["id"], episode=2)
    assert _places(client, headers, show["id"], episode=2) == [(None, service)]


def test_a_show_needs_an_episode_and_an_unwatched_one_is_not_found(client, alice):
    _, headers = alice
    show = _show(client, headers)
    url = f"/media/{show['id']}/watch-place"
    assert client.put(url, json={"screen": "tv"}, headers=headers).status_code == 422
    assert client.put(url, json={"season": 1, "episode": 1, "screen": "tv"}, headers=headers).status_code == 404
    film = _film(client, headers)
    assert client.put(f"/media/{film['id']}/watch-place", json={"screen": "tv"}, headers=headers).status_code == 404


def test_only_the_owner_can_place_a_watch(client, alice, bob):
    _, alice_headers = alice
    _, bob_headers = bob
    film = _film(client, alice_headers, status="completed")
    r = client.put(f"/media/{film['id']}/watch-place", json={"screen": "phone"}, headers=bob_headers)
    assert r.status_code == 404
    assert client.get(f"/media/{film['id']}/rewatch-events", headers=alice_headers).json()[0]["screen"] is None


def test_signed_out_is_refused(client, alice):
    _, headers = alice
    film = _film(client, headers, status="completed")
    assert client.put(f"/media/{film['id']}/watch-place", json={"screen": "phone"}).status_code == 401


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
        json={"screen": "tv", "provider_id": service},
        headers=headers,
    )
    assert r.status_code == 200, r.text
    assert _places(client, headers, show["id"], episode=1) == [("tv", service), (None, None)]
    assert first != newest
    missing = client.put(f"/media/{show['id']}/rewatch-events/999999/place", json={"screen": "tv"}, headers=headers)
    assert missing.status_code == 404


def test_the_episode_list_shows_the_first_watch_place(client, alice):
    _, headers = alice
    show = _show(client, headers)
    _put_watch(client, headers, show["id"], episode=1)
    _place_episode(client, headers, show["id"], body={"screen": "computer"})
    listed = client.get(f"/media/{show['id']}/episodes", headers=headers).json()
    watched = [w for w in listed["watched"] if w["episode"] == 1]
    assert watched[0]["screen"] == "computer"
    assert watched[0]["provider_id"] is None


def test_the_diary_shows_the_place_and_the_service_of_each_watch(client, alice):
    _, headers = alice
    show = _show(client, headers)
    service = _provider(8604, "Diary Service")
    _put_watch(client, headers, show["id"], episode=1)
    _place_episode(client, headers, show["id"], body={"screen": "tv", "provider_id": service})
    diary = client.get("/diary", headers=headers)
    assert diary.status_code == 200, diary.text
    entry = next(row for row in diary.json() if row["season"] == 1 and row["episode"] == 1)
    assert (entry["screen"], entry["provider_id"]) == ("tv", service)
