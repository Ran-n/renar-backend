#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 03:01:03.240907
Revised: 2026/12/14 03:43:42.680144

The library export reads each watch's streaming service without a query per
watch: the same number of statements however many watches and services there are."""

import pytest
from _query_count import recorded_queries

from renar_backend.database import SessionLocal
from renar_backend.models import EpisodeWatch, LibraryEntry, StreamingProvider, User, WatchEvent, WatchPlace
from renar_backend.users import export_library

pytestmark = pytest.mark.regression


def _seed_watches(user_id: int, first_season: int, count: int) -> None:
    """``count`` streaming watches and as many watch events from ``first_season`` on, each on its own service."""
    with SessionLocal() as db:
        entry = db.query(LibraryEntry).filter(LibraryEntry.user_id == user_id).one()
        for n in range(count):
            provider = StreamingProvider(name=f"Service {user_id}-{n}")
            db.add(provider)
            db.flush()
            db.add(
                EpisodeWatch(
                    media_item_id=entry.id,
                    season=first_season + n,
                    episode=1,
                    place=WatchPlace.streaming,
                    provider_id=provider.id,
                )
            )
            db.add(
                WatchEvent(
                    media_item_id=entry.id,
                    season=first_season + n,
                    episode=1,
                    place=WatchPlace.streaming,
                    provider_id=provider.id,
                )
            )
        db.commit()


def _library_queries(user_id: int) -> tuple[list[dict], int]:
    with recorded_queries() as seen, SessionLocal() as db:
        rows = export_library.library(export_library.library_entries(db.get(User, user_id), db))
    return rows, len(seen)


def test_each_watch_s_service_is_loaded_with_the_library(client, alice):
    user, headers = alice
    client.post("/media", json={"media_type": "tv_show", "title": "Dark", "url": "https://x.example"}, headers=headers)
    _seed_watches(user["id"], 1, 2)
    _, few = _library_queries(user["id"])
    _seed_watches(user["id"], 3, 6)
    rows, many = _library_queries(user["id"])
    assert many == few
    watches = rows[0]["episode_watches"]
    assert len(watches) == 8
    assert {w["provider_name"] for w in watches} >= {f"Service {user['id']}-5"}
    assert {e["provider_name"] for e in rows[0]["watch_events"]} >= {f"Service {user['id']}-5"}
