#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 20:38:09.174803
Revised: 2026/12/10 22:01:37.151772

Shared fixtures and seeds for the catalog cache tests (item 85).
"""

import base64
import io
from datetime import timedelta

from _catalog_helpers import seed_title
from fastapi import HTTPException, status
from PIL import Image as PILImage

from renar_backend.database import SessionLocal
from renar_backend.models import MediaType, Title, User, utcnow
from renar_backend.tmdb import tmdb_store

RAW_TV = {
    "name": "The Show",
    "first_air_date": "2020-01-05",
    "last_air_date": "2023-05-01",
    "overview": "A show about tests.",
    "tagline": "Trust nothing.",
    "status": "Returning Series",
    "episode_run_time": [40],
    "number_of_episodes": 16,
    "number_of_seasons": 2,
    "genres": [{"name": "Drama"}],
    "poster_path": "/p.jpg",
    "next_episode_to_air": {"air_date": "2030-01-01"},
    "created_by": [{"id": 21, "name": "Cora Creator"}],
    "seasons": [
        {"season_number": 1, "name": "Season 1", "episode_count": 8},
        {"season_number": 2, "name": "Season 2", "episode_count": 8},
    ],
}

RAW_SEASON = {
    "episodes": [
        {"episode_number": 1, "name": "Pilot", "air_date": "2020-01-05", "runtime": 40, "overview": "It begins."},
        {"episode_number": 2, "name": "Second", "air_date": "2020-01-12", "runtime": 40, "overview": ""},
    ]
}

RAW_CREDITS = {
    "cast": [{"id": 11, "name": "Ana Actor", "character": "Lead", "profile_path": "/a.jpg"}],
    "crew": [{"id": 12, "name": "Dan Director", "job": "Director"}],
}


def _tmdb_down(path, params=None):
    raise HTTPException(status_code=status.HTTP_502_BAD_GATEWAY, detail="Could not reach TMDB")


def _tmdb_must_not_be_called(path, params=None):
    raise AssertionError(f"unexpected TMDB fetch: {path}")


def add_show(client, headers, monkeypatch, *, tmdb_id: int = 100) -> dict:
    """Track a TV show by the Renar id of its catalog title; the add itself
    syncs details from (patched) TMDB."""
    monkeypatch.setattr(tmdb_store, "tmdb_get", lambda path, params=None: RAW_TV)
    db = SessionLocal()
    try:
        existing = db.query(Title).filter_by(media_type=MediaType.tv_show, tmdb_id=tmdb_id).first()
        title_id = existing.id if existing else seed_title(db, MediaType.tv_show, tmdb_id=tmdb_id, title="The Show")
    finally:
        db.close()
    r = client.post("/media", json={"media_type": "tv_show", "title_id": title_id}, headers=headers)
    assert r.status_code == 201, r.text
    return r.json()


def _set_premium(user_id: int) -> None:
    db = SessionLocal()
    try:
        db.get(User, user_id).premium_until = utcnow() + timedelta(days=30)
        db.commit()
    finally:
        db.close()


def _png_b64() -> str:
    img = PILImage.new("RGB", (20, 30), (200, 30, 30))
    out = io.BytesIO()
    img.save(out, format="PNG")
    return base64.b64encode(out.getvalue()).decode()
