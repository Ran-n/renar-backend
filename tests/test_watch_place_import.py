#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 10:24:56.846333
Revised: 2026/12/20 17:56:55.050729

Item 66: importing a file's watch places. A service the server doesn't know is added under TMDB's
own name when TMDB lists its id (never the file's); otherwise the watch keeps only its screen, and a screen the
server doesn't know is dropped."""

import pytest
from _place_helpers import episode_places, import_rows, list_services, show_row, user_id

from renar_backend.database import SessionLocal
from renar_backend.models import StreamingProvider
from renar_backend.tmdb import watch_providers

pytestmark = pytest.mark.regression

FROM_FILE = 8802
UNLISTED = 8803


def test_an_unknown_service_listed_by_tmdb_is_added_with_tmdbs_name_not_the_files(client, alice, monkeypatch):
    list_services(monkeypatch, listed={FROM_FILE})
    _, headers = alice
    import_rows(
        client,
        headers,
        [
            show_row([
                {
                    "season": 1,
                    "episode": 1,
                    "watched_at": "2016-05-05T10:00:00+00:00",
                    "screen": "tv",
                    "provider_id": FROM_FILE,
                    "provider_name": "From The File",
                }
            ])
        ],
    )
    db = SessionLocal()
    try:
        row = db.get(StreamingProvider, FROM_FILE)
        assert row is not None and row.name == "Listed"  # TMDB's name from its list, not the file's
    finally:
        db.close()
    assert ("tv", FROM_FILE) in episode_places(user_id(client, headers))


def test_an_unknown_service_tmdb_does_not_list_is_left_out_and_the_screen_kept(client, alice, monkeypatch):
    list_services(monkeypatch, listed=set())
    _, headers = alice
    import_rows(
        client,
        headers,
        [
            show_row([
                {
                    "season": 1,
                    "episode": 1,
                    "watched_at": "2016-05-06T10:00:00+00:00",
                    "screen": "tv",
                    "provider_id": UNLISTED,
                    "provider_name": "Nobody Lists Me",
                }
            ])
        ],
    )
    db = SessionLocal()
    try:
        assert db.get(StreamingProvider, UNLISTED) is None
    finally:
        db.close()
    assert ("tv", None) in episode_places(user_id(client, headers))


def test_with_tmdb_down_an_unknown_service_is_left_out_and_the_screen_kept(client, alice, monkeypatch):
    from fastapi import HTTPException

    def down(path, params=None):
        raise HTTPException(status_code=503, detail="TMDB down")

    monkeypatch.setattr(watch_providers, "_cached", None)
    monkeypatch.setattr(watch_providers, "tmdb_get", down)
    _, headers = alice
    import_rows(
        client,
        headers,
        [
            show_row([
                {
                    "season": 1,
                    "episode": 2,
                    "watched_at": "2016-05-07T10:00:00+00:00",
                    "screen": "tv",
                    "provider_id": 8804,
                    "provider_name": "Offline",
                }
            ])
        ],
    )
    assert ("tv", None) in episode_places(user_id(client, headers))


def test_a_screen_the_server_does_not_know_is_dropped_and_a_known_one_is_kept(client, alice, monkeypatch):
    list_services(monkeypatch, listed=set())
    _, headers = alice
    import_rows(
        client,
        headers,
        [
            show_row([
                {"season": 1, "episode": 1, "watched_at": "2016-05-08T10:00:00+00:00", "screen": "moon"},
                {"season": 1, "episode": 2, "watched_at": "2016-05-09T10:00:00+00:00", "screen": "cinema"},
            ])
        ],
    )
    places = episode_places(user_id(client, headers))
    assert (None, None) in places
    assert ("cinema", None) in places


def test_our_own_platforms_are_imported_with_tmdb_down(client, alice, monkeypatch):
    from fastapi import HTTPException

    def down(path, params=None):
        raise HTTPException(status_code=503, detail="TMDB down")

    monkeypatch.setattr(watch_providers, "_cached", None)
    monkeypatch.setattr(watch_providers, "tmdb_get", down)
    _, headers = alice
    watch = {"season": 1, "episode": 1, "watched_at": "2016-05-08T10:00:00+00:00", "provider_id": 1_000_005}
    import_rows(client, headers, [show_row([watch])])
    assert (None, 1_000_005) in episode_places(user_id(client, headers))
