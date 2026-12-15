#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 19:55:03.390529
Revised: 2026/12/10 19:55:03.390529

Season rating test helpers: a show with catalog episodes, watch and rate calls, and the show fixture.
"""

from datetime import date, timedelta
from typing import NamedTuple

from _catalog_helpers import catalog_title_id

from renar_backend.database import SessionLocal
from renar_backend.models import Episode, LibraryEntry, utc_today

PAST = utc_today() - timedelta(days=30)
FUTURE = utc_today() + timedelta(days=30)


def _show(client, headers, **overrides) -> dict:
    payload = {
        "media_type": "tv_show",
        "title": "Dark",
        "title_id": catalog_title_id("tv_show", 70523, "Dark"),
    } | overrides
    r = client.post("/media", json=payload, headers=headers)
    assert r.status_code == 201, r.text
    return r.json()


def _catalog(item_id: int, *episodes: tuple[int, int, date | None]) -> None:
    """Seed the Episode catalog of the show behind `item_id` with
    (season, number, air_date) rows."""
    db = SessionLocal()
    try:
        title_id = db.get(LibraryEntry, item_id).title_id
        for season, number, air_date in episodes:
            db.add(Episode(title_id=title_id, season=season, episode_number=number, air_date=air_date))
        db.commit()
    finally:
        db.close()


class _EpisodeRef(NamedTuple):
    item_id: int
    season: int
    episode: int


def _watch(client, headers, ref: _EpisodeRef, **body) -> dict:
    return _put_episode(client, headers, ref, payload={"watched": True, **body})


def _unwatch(client, headers, ref: _EpisodeRef) -> dict:
    return _put_episode(client, headers, ref, payload={"watched": False})


def _put_episode(client, headers, ref: _EpisodeRef, *, payload: dict) -> dict:
    r = client.put(f"/media/{ref.item_id}/episodes/{ref.season}/{ref.episode}", json=payload, headers=headers)
    assert r.status_code == 200, r.text
    return r.json()


class _SeasonRef(NamedTuple):
    item_id: int
    season: int


def _rate(client, headers, ref: _SeasonRef, *, rating: int):
    return client.put(f"/media/{ref.item_id}/seasons/{ref.season}/rating", json={"rating": rating}, headers=headers)


def _episodes(client, headers, item_id: int) -> dict:
    r = client.get(f"/media/{item_id}/episodes", headers=headers)
    assert r.status_code == 200, r.text
    return r.json()


def make_show(client, alice):
    """A show with a two-episode aired season 1 and a season 2 whose second
    episode has not aired; returns (item, headers)."""
    _, headers = alice
    item = _show(client, headers)
    _catalog(item["id"], (1, 1, PAST), (1, 2, PAST), (2, 1, PAST), (2, 2, FUTURE))
    return item, headers
