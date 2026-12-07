#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 10:16:14.925854
Revised: 2026/12/07 15:39:14.161335

Shared fixtures for the item-65 people tests.
"""

from sqlalchemy import text

from renar_backend.models import MediaType, Title

CREDITS = {
    "id": 1,
    "cast": [
        {"id": 101, "name": "Ana Actor", "character": "Lead", "profile_path": "/a.jpg"},
        {"id": 102, "name": "Ben Actor", "character": "Friend", "profile_path": None},
    ],
    "crew": [
        {"id": 201, "name": "Dana Director", "job": "Director"},
        {"id": 202, "name": "Eli Editor", "job": "Editor"},
    ],
}


def title_row(db, media_type: MediaType, tmdb_id: int, *, name: str) -> Title:
    title = Title(media_type=media_type, tmdb_id=tmdb_id, title=name, title_key=None)
    db.add(title)
    db.flush()
    return title


def people_rows(db, title_id: int) -> list[tuple[str, str, int, str | None]]:
    rows = db.execute(
        text(
            "SELECT p.tmdb_id, tp.role::text, tp.position, tp.character FROM title_people tp "
            "JOIN people p ON p.id = tp.person_id WHERE tp.title_id = :t ORDER BY tp.role, tp.position"
        ),
        {"t": title_id},
    )
    return [tuple(row) for row in rows]
