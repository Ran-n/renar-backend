#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 11:22:01.805025
Revised: 2026/12/10 19:52:09.121948

Watch history through both importers (items 58, 59 and 61): a TV Time run invents no status
date and keeps every film's file date, including for films already in the library; a Renar
file keeps each watch's clock and origin, skips unreadable rows, and still imports when it
comes from a version without those keys (0.24.0).
"""

from datetime import UTC, datetime

import pytest
from _catalog_helpers import catalog_title_id
from _gdpr_zip import build_gdpr_zip
from test_imports import _patch_tmdb, _run
from test_renar_import import _wait_for_ready
from test_watch_origin import _library_archive

from renar_backend.database import SessionLocal
from renar_backend.models import DateOrigin, EpisodeWatch, LibraryEntry, StatusChange, WatchEvent

pytestmark = pytest.mark.regression

HEAT = {"id": 777, "title": "Heat", "release_date": "1995-12-15"}
FILE_DAY = datetime(2014, 3, 3, 21, 0, tzinfo=UTC)
OWN_DAY = datetime(2012, 6, 6, 12, 0, tzinfo=UTC)


def _heat_watch(created_at: str = "2014-03-03 21:00:00") -> dict:
    return {
        "movie_name": "Heat",
        "type": "watch",
        "runtime": "0",
        "release_date": "1995-12-15",
        "created_at": created_at,
    }


def _film_events(item_id: int) -> list[tuple[datetime, DateOrigin | None]]:
    with SessionLocal() as db:
        rows = db.query(WatchEvent).filter(WatchEvent.media_item_id == item_id).order_by(WatchEvent.id)
        return [(e.watched_at, e.date_origin) for e in rows]


def _last_watched(item_id: int) -> datetime | None:
    with SessionLocal() as db:
        return db.get(LibraryEntry, item_id).last_watched_at


def _completed_heat_without_a_date(client, headers) -> int:
    film = client.post(
        "/media",
        json={"media_type": "film", "title_id": catalog_title_id("film", 777, "Heat"), "status": "completed"},
        headers=headers,
    ).json()
    with SessionLocal() as db:
        db.query(WatchEvent).filter(WatchEvent.media_item_id == film["id"]).delete()
        db.get(LibraryEntry, film["id"]).last_watched_at = None
        db.commit()
    return film["id"]


def test_a_tv_time_run_dates_no_status_it_sets(client, alice, monkeypatch):
    user, _ = alice
    _patch_tmdb(monkeypatch, show_matches={"100": ({"id": 555, "name": "Dark"}, {})}, movie_match=HEAT)
    zip_bytes = build_gdpr_zip(
        shows=[{"tv_show_id": "100", "tv_show_name": "Dark", "is_favorited": "0"}],
        followed=[{"tv_show_id": "100", "archived": "0"}],
        episode_events=[{"s_id": "100", "s_no": "1", "ep_no": "1", "created_at": "2026-01-01 00:00:00"}],
        movie_events=[_heat_watch()],
    )
    assert _run(user["id"], zip_bytes).get("error") is None
    with SessionLocal() as db:
        rows = (
            db.query(StatusChange.changed_at)
            .join(LibraryEntry, LibraryEntry.id == StatusChange.media_item_id)
            .filter(LibraryEntry.user_id == user["id"])
            .all()
        )
    assert len(rows) == 2
    assert [changed_at for (changed_at,) in rows] == [None, None]


def test_a_new_tv_time_film_gets_the_file_date_as_its_first_watch(client, alice, monkeypatch):
    user, headers = alice
    _patch_tmdb(monkeypatch, movie_match=HEAT)
    assert _run(user["id"], build_gdpr_zip(movie_events=[_heat_watch()])).get("error") is None
    item = client.get(f"/media/by-title/{catalog_title_id('film', 777)}", headers=headers).json()
    assert _film_events(item["id"]) == [(FILE_DAY, DateOrigin.imported)]
    assert _last_watched(item["id"]) == FILE_DAY
    diary = client.get("/diary", params={"type": "film"}, headers=headers).json()
    assert [datetime.fromisoformat(row["watched_at"]) for row in diary] == [FILE_DAY]


def test_a_film_already_in_the_library_without_a_date_takes_the_file_date(client, alice, monkeypatch):
    user, headers = alice
    item_id = _completed_heat_without_a_date(client, headers)
    _patch_tmdb(monkeypatch, movie_match=HEAT)
    assert _run(user["id"], build_gdpr_zip(movie_events=[_heat_watch()])).get("error") is None
    assert _film_events(item_id) == [(FILE_DAY, DateOrigin.imported)]
    assert _last_watched(item_id) == FILE_DAY


def test_a_film_already_in_the_library_with_a_date_keeps_its_own(client, alice, monkeypatch):
    user, headers = alice
    film = client.post(
        "/media",
        json={"media_type": "film", "title_id": catalog_title_id("film", 777, "Heat"), "status": "completed"},
        headers=headers,
    ).json()
    r = client.patch(f"/media/{film['id']}/watch-date", json={"watched_at": OWN_DAY.isoformat()}, headers=headers)
    assert r.status_code == 200, r.text
    _patch_tmdb(monkeypatch, movie_match=HEAT)
    assert _run(user["id"], build_gdpr_zip(movie_events=[_heat_watch()])).get("error") is None
    assert _film_events(film["id"]) == [(OWN_DAY, DateOrigin.edited)]
    assert _last_watched(film["id"]) == OWN_DAY


def test_a_watched_and_rewatched_film_is_dated_by_its_first_watch(client, alice, monkeypatch):
    user, headers = alice
    _patch_tmdb(monkeypatch, movie_match=HEAT)
    rewatch = {**_heat_watch("2018-01-01 10:00:00"), "type": "rewatch"}
    assert _run(user["id"], build_gdpr_zip(movie_events=[_heat_watch(), rewatch])).get("error") is None
    item = client.get(f"/media/by-title/{catalog_title_id('film', 777)}", headers=headers).json()
    events = _film_events(item["id"])
    assert events[0] == (FILE_DAY, DateOrigin.imported)
    assert {origin for _, origin in events} == {DateOrigin.imported}


def _renar_import(client, headers, rows: list[dict]) -> None:
    r = client.post(
        "/import", files={"file": ("x.7z", _library_archive(rows), "application/x-7z-compressed")}, headers=headers
    )
    assert r.status_code == 202, r.text
    assert _wait_for_ready(client, headers)["error"] is None


def _episode_rows(client, headers, tmdb_id: int) -> list[tuple]:
    item = client.get(f"/media/by-title/{catalog_title_id('tv_show', tmdb_id)}", headers=headers).json()
    with SessionLocal() as db:
        rows = db.query(EpisodeWatch).filter(EpisodeWatch.media_item_id == item["id"]).order_by(EpisodeWatch.episode)
        return [(w.episode, w.utc_offset_minutes, w.date_origin) for w in rows]


def _show_row(tmdb_id: int, watches: list[dict], **extra) -> dict:
    return {
        "source": "series",
        "title": f"Show {tmdb_id}",
        "ref": str(tmdb_id),
        "status": "watching",
        "episode_watches": watches,
        **extra,
    }


def test_a_renar_file_keeps_each_watch_clock_and_drops_one_out_of_range(client, alice):
    _, headers = alice
    watches = [
        {"season": 1, "episode": 1, "watched_at": "2025-01-01T22:30:00+00:00", "utc_offset_minutes": 120},
        {"season": 1, "episode": 2, "watched_at": "2025-01-02T22:30:00+00:00", "utc_offset_minutes": 9999},
        {"season": 1, "episode": 3, "watched_at": "2025-01-03T22:30:00+00:00", "utc_offset_minutes": "x"},
        {"season": 1, "episode": 4, "watched_at": "2025-01-04T22:30:00+00:00", "date_origin": "bulk"},
    ]
    _renar_import(client, headers, [_show_row(970, watches)])
    assert _episode_rows(client, headers, 970) == [
        (1, 120, None),
        (2, None, None),
        (3, None, None),
        (4, None, DateOrigin.bulk),
    ]


def test_a_file_from_0_24_0_without_the_new_keys_still_imports(client, alice):
    _, headers = alice
    old_row = _show_row(971, [{"season": 1, "episode": 1, "rating": 70, "watched_at": "2024-05-05T10:00:00+00:00"}])
    _renar_import(client, headers, [old_row])
    assert _episode_rows(client, headers, 971) == [(1, None, None)]
    item = client.get(
        f"/media/by-title/{catalog_title_id('tv_show', 971)}",
        headers=headers,
    ).json()
    history = client.get(f"/media/{item['id']}/status-history", headers=headers).json()
    assert [(row["status"], row["changed_at"]) for row in history] == [("watching", None)]


def test_unreadable_watch_event_rows_are_skipped_and_the_good_ones_kept(client, alice, caplog):
    _, headers = alice
    good = {"season": 1, "episode": 1, "watched_at": "2025-02-02T10:00:00+00:00", "is_first_watch": False}
    row = _show_row(
        972,
        [{"season": 1, "episode": 1, "watched_at": "2025-01-01T10:00:00+00:00"}],
        watch_events=[
            good,
            {"season": "one", "episode": 1, "watched_at": "2025-02-03T10:00:00+00:00"},
            {"season": 1, "episode": 1, "watched_at": "not a date"},
            {"season": 1, "episode": 1},
            "junk",
            {**good, "watched_at": "2025-02-04T10:00:00+00:00", "rating": 1000},
        ],
    )
    _renar_import(client, headers, [row])
    item = client.get(
        f"/media/by-title/{catalog_title_id('tv_show', 972)}",
        headers=headers,
    ).json()
    events = client.get(
        f"/media/{item['id']}/rewatch-events", params={"season": 1, "episode": 1}, headers=headers
    ).json()
    assert sorted((e["watched_at"][:10], e["rating"]) for e in events) == [("2025-02-02", None), ("2025-02-04", None)]
    assert "left out" in caplog.text or "dropped" in caplog.text.lower()
