#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 11:22:01.762058
Revised: 2026/12/07 15:39:19.662193

Item 66, regression: a service taken from GET /streaming/providers can be set as a watch's
place even though no import stored it before (the frontend got 422 "Unknown streaming
service"). The first use stores TMDB's row; an id TMDB doesn't list is still refused, and
setting the same service again adds no second row.
"""

from typing import NamedTuple

import pytest
from _place_helpers import episode_places, list_services, user_id

from renar_backend.database import SessionLocal
from renar_backend.models import StreamingProvider
from renar_backend.tmdb import watch_providers

pytestmark = pytest.mark.regression

LISTED = 8
UNLISTED = 999_003


@pytest.fixture(autouse=True)
def _fresh_cache():
    watch_providers._cached = None
    yield
    watch_providers._cached = None


def _watched_show(client, headers, episodes: int = 1) -> int:
    show = client.post(
        "/media", json={"media_type": "tv_show", "title": "Listed Place", "total_episodes": episodes}, headers=headers
    ).json()
    for number in range(1, episodes + 1):
        client.put(f"/media/{show['id']}/episodes/1/{number}", json={"watched": True}, headers=headers)
    return show["id"]


class _Episode(NamedTuple):
    """An episode of season 1 of a show in the library."""

    show_id: int
    number: int = 1


def _set_streaming(client, headers, episode: _Episode, *, provider_id: int):
    return client.put(
        f"/media/{episode.show_id}/watch-place",
        json={"season": 1, "episode": episode.number, "place": "streaming", "provider_id": provider_id},
        headers=headers,
    )


def _stored_services() -> list[tuple[int, str]]:
    with SessionLocal() as db:
        return [(p.id, p.name) for p in db.query(StreamingProvider).order_by(StreamingProvider.id)]


def test_a_listed_service_never_stored_before_can_be_set_and_reads_back(client, alice, monkeypatch):
    # Given a service only the TMDB list knows
    _, headers = alice
    list_services(monkeypatch, {LISTED})
    listed_id = client.get("/streaming/providers", headers=headers).json()[0]["id"]
    show_id = _watched_show(client, headers)
    # When the app sets it as the episode's place
    r = _set_streaming(client, headers, _Episode(show_id), provider_id=listed_id)
    # Then it is stored with TMDB's name and comes back on the episode
    assert r.status_code == 200, r.text
    watched = client.get(f"/media/{show_id}/episodes", headers=headers).json()["watched"][0]
    assert (watched["place"], watched["provider_id"]) == ("streaming", LISTED)
    assert _stored_services() == [(LISTED, "Listed")]


def test_an_unlisted_service_is_still_refused_and_nothing_is_stored(client, alice, monkeypatch):
    _, headers = alice
    list_services(monkeypatch, {LISTED})
    show_id = _watched_show(client, headers)
    r = _set_streaming(client, headers, _Episode(show_id), provider_id=UNLISTED)
    assert r.status_code == 422
    assert r.json()["detail"] == "Unknown streaming service"
    assert _stored_services() == []
    assert episode_places(user_id(client, headers)) == [(None, None)]


def test_setting_the_same_service_twice_stores_one_row(client, alice, monkeypatch):
    _, headers = alice
    list_services(monkeypatch, {LISTED})
    show_id = _watched_show(client, headers, episodes=2)
    assert _set_streaming(client, headers, _Episode(show_id, 1), provider_id=LISTED).status_code == 200
    assert _set_streaming(client, headers, _Episode(show_id, 2), provider_id=LISTED).status_code == 200
    assert _stored_services() == [(LISTED, "Listed")]
    assert episode_places(user_id(client, headers)) == [("streaming", LISTED), ("streaming", LISTED)]


def test_a_listed_service_can_be_set_on_a_rewatch_event(client, alice, monkeypatch):
    _, headers = alice
    list_services(monkeypatch, {LISTED})
    show_id = _watched_show(client, headers)
    client.post(f"/media/{show_id}/rewatch", json={"season": 1, "episode": 1}, headers=headers)
    scope = {"season": 1, "episode": 1}
    event = client.get(f"/media/{show_id}/rewatch-events", params=scope, headers=headers).json()[0]
    r = client.put(
        f"/media/{show_id}/rewatch-events/{event['id']}/place",
        json={"place": "streaming", "provider_id": LISTED},
        headers=headers,
    )
    assert r.status_code == 200, r.text
    assert _stored_services() == [(LISTED, "Listed")]


def test_with_tmdb_down_a_service_not_stored_is_refused(client, alice, monkeypatch):
    _, headers = alice
    show_id = _watched_show(client, headers)
    monkeypatch.setattr(watch_providers, "all_providers", _tmdb_down)
    assert _set_streaming(client, headers, _Episode(show_id), provider_id=LISTED).status_code == 422
    assert _stored_services() == []


def _tmdb_down():
    from fastapi import HTTPException

    raise HTTPException(status_code=502, detail="TMDB unavailable")
