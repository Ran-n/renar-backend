#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 19:56:00.353784
Revised: 2026/12/10 19:56:00.353784

TMDB store test helpers: the recorded TV payload, a show add through the media route, and a title maker.
"""

from _catalog_helpers import catalog_title_id

from renar_backend.models import MediaType, Title
from renar_backend.tmdb import tmdb_store

RAW_TV = {
    "name": "The Show",
    "first_air_date": "2020-01-05",
    "overview": "A show about tests.",
    "tagline": "Trust nothing.",
    "status": "Returning Series",
    "episode_run_time": [40],
    "number_of_episodes": 16,
    "number_of_seasons": 2,
    "genres": [{"name": "Drama"}],
    "poster_path": "/p.jpg",
    "next_episode_to_air": {"air_date": "2030-01-01"},
}


def add_show(client, headers, monkeypatch, *, tmdb_id: int = 100) -> dict:
    monkeypatch.setattr(tmdb_store, "tmdb_get", lambda path, params=None: RAW_TV)
    r = client.post(
        "/media",
        json={
            "media_type": "tv_show",
            "title": "The Show",
            "title_id": catalog_title_id("tv_show", tmdb_id, "The Show"),
        },
        headers=headers,
    )
    assert r.status_code == 201, r.text
    return r.json()


def _make_title(db, media_type: MediaType = MediaType.tv_show, tmdb_id: int = 1) -> Title:
    t = Title(title="Test", media_type=media_type, tmdb_id=tmdb_id, year=2020)
    db.add(t)
    db.commit()
    db.refresh(t)
    return t
