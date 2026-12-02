#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 10:24:56.798621
Revised: 2026/12/01 10:28:43.060418

Shared fixtures for the item-66 place transfer tests.
"""

from test_renar_import import _wait_for_ready
from test_watch_origin import _library_archive

from renar_backend.database import SessionLocal
from renar_backend.models import EpisodeWatch, LibraryEntry, StreamingProvider
from renar_backend.tmdb import watch_providers


def stored_service(provider_id: int, name: str = "Known Service") -> None:
    db = SessionLocal()
    try:
        db.merge(StreamingProvider(id=provider_id, name=name, logo_path=None))
        db.commit()
    finally:
        db.close()


def list_services(monkeypatch, listed: set[int]) -> None:
    monkeypatch.setattr(watch_providers, "_cached", None)

    def fake_get(path, params=None):
        return {
            "results": [
                {"provider_id": pid, "provider_name": "Listed", "logo_path": "/l.png", "display_priority": 1}
                for pid in listed
            ]
        }

    monkeypatch.setattr(watch_providers, "tmdb_get", fake_get)


def episode_places(user_id: int) -> list[tuple[str | None, int | None]]:
    db = SessionLocal()
    try:
        rows = (
            db.query(EpisodeWatch.place, EpisodeWatch.provider_id)
            .join(LibraryEntry, LibraryEntry.id == EpisodeWatch.media_item_id)
            .filter(LibraryEntry.user_id == user_id)
            .order_by(EpisodeWatch.season, EpisodeWatch.episode)
            .all()
        )
        return [(place.value if place is not None else None, pid) for place, pid in rows]
    finally:
        db.close()


def user_id(client, headers) -> int:
    return client.get("/auth/me", headers=headers).json()["id"]


def import_rows(client, headers, rows: list[dict]) -> None:
    archive = _library_archive(rows)
    r = client.post(
        "/import", files={"file": ("renar-export.7z", archive, "application/x-7z-compressed")}, headers=headers
    )
    assert r.status_code == 202, r.text
    assert _wait_for_ready(client, headers)["error"] is None


def show_row(watches: list[dict]) -> dict:
    return {
        "media_type": "tv_show",
        "title": "Place Import",
        "tmdb_id": 9601,
        "status": "watching",
        "total_episodes": 3,
        "episode_watches": watches,
    }
