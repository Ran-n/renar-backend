#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/08/18 00:00:00.000000
Revised: 2026/12/15 08:07:31.884704

Unit tests for the tvdb/ package's fetch/shape helpers, independent of the
TV Time import flow that consumes them (see test_tvdb_fallback.py for that).
"""

import pytest

from renar_backend.database import SessionLocal
from renar_backend.models import Episode, MediaType, Title
from renar_backend.tvdb import tvdb_store
from renar_backend.tvdb.tvdb_store import (
    fetch_series_episodes,
    fetch_series_extended,
    series_names,
    series_summary,
    sync_tvdb_episodes,
)

EXTENDED = {
    "id": 200,
    "name": "No One Could Live Here",
    "aliases": [{"name": "Aqui no hay quien viva"}, "Alt Name"],
    "image": "https://artworks.thetvdb.com/banners/posters/200.jpg",
    "overview": "A building full of neighbors.",
    "status": {"name": "Ended"},
    "averageRuntime": 70,
    "year": "2003",
}

EPISODES_PAGE = {
    "episodes": [
        {"seasonNumber": 1, "number": 1, "name": "Pilot", "aired": "2003-09-22", "runtime": 52},
        {"seasonNumber": 1, "number": 2, "name": "Episode Two", "aired": "2003-09-29"},
        {"seasonNumber": 2, "number": 1, "name": "S2E1", "aired": None},
        {"seasonNumber": None, "number": 3, "name": "Bad row, no season"},
    ]
}


def test_fetch_series_extended_delegates_to_tvdb_get(monkeypatch):
    calls = []

    def fake_get(path, params=None):
        calls.append(path)
        return EXTENDED

    monkeypatch.setattr(tvdb_store, "tvdb_get", fake_get)
    result = fetch_series_extended("200")
    assert result == EXTENDED
    assert calls == ["/series/200/extended"]


def test_fetch_series_extended_returns_none_when_tvdb_has_nothing(monkeypatch):
    monkeypatch.setattr(tvdb_store, "tvdb_get", lambda path, params=None: None)
    assert fetch_series_extended("999") is None


def test_series_names_dedupes_and_caps_at_twelve():
    aliases = [{"name": "Primary"}] + [f"Alt{i}" for i in range(1, 16)]  # 15 aliases, one a dupe of the name
    data = {"name": "Primary", "aliases": aliases}
    names = series_names(data)
    assert names[0] == "Primary"
    assert len(names) == 12
    assert names.count("Primary") == 1


def test_series_summary_maps_fields():
    summary = series_summary("200", EXTENDED)
    assert summary == {
        "tvdb_id": 200,
        "name": "No One Could Live Here",
        "poster_url": "https://artworks.thetvdb.com/banners/posters/200.jpg",
        "overview": "A building full of neighbors.",
        "show_status": "Ended",
        "runtime_minutes": 70,
        "year": 2003,
    }


@pytest.mark.parametrize(
    "image",
    [
        "https://example.com/poster.jpg",  # another host: never served from the image store
        "https://artworks.thetvdb.com/" + "a" * 300,  # past the stored key's length
        12345,  # not a URL at all
    ],
)
def test_a_poster_tvdb_could_never_serve_is_not_stored(image):
    """Regression: TheTVDB's image went onto the shared title unchecked."""
    assert series_summary("200", {**EXTENDED, "image": image})["poster_url"] is None


def test_a_record_of_the_wrong_shape_maps_to_nothing_instead_of_failing():
    """Regression: a status given as text, a numeric name or text aliases raised AttributeError."""
    odd = {"name": 7, "aliases": "x", "status": "Ended", "overview": ["o"], "averageRuntime": "70", "image": None}
    assert series_names(odd) == []
    summary = series_summary("5", odd)
    assert summary["name"] is None and summary["show_status"] is None and summary["overview"] is None
    assert summary["runtime_minutes"] is None


@pytest.mark.parametrize("year", ["99999999999", 99999, "2101", True, "\u00b2", "0000"])
def test_a_year_past_any_real_one_is_left_out(year):
    """Regression: an int4-overflowing year reached the title's column."""
    assert series_summary("200", {**EXTENDED, "year": year})["year"] is None


def test_episodes_of_the_wrong_shape_are_skipped(monkeypatch):
    episodes = [
        "not a record",
        {"seasonNumber": "1", "number": 1},
        {"seasonNumber": 1, "number": 2**31},
        {"seasonNumber": True, "number": 1},
        {"seasonNumber": 1, "number": 3, "name": 5, "aired": 20200101},
    ]
    monkeypatch.setattr(tvdb_store, "tvdb_get", lambda path, params=None: {"episodes": episodes})
    assert fetch_series_episodes("200") == [
        {"season": 1, "episode_number": 3, "name": None, "air_date": 20200101, "runtime": None}
    ]
    assert tvdb_store._air_date(20200101) is None  # not text: no date rather than a TypeError


def test_series_summary_handles_missing_fields():
    summary = series_summary("5", {})
    assert summary == {
        "tvdb_id": 5,
        "name": None,
        "poster_url": None,
        "overview": None,
        "show_status": None,
        "runtime_minutes": None,
        "year": None,
    }


def test_fetch_series_episodes_maps_and_skips_bad_rows(monkeypatch):
    monkeypatch.setattr(tvdb_store, "tvdb_get", lambda path, params=None: EPISODES_PAGE)
    episodes = fetch_series_episodes("200")
    assert episodes == [
        {"season": 1, "episode_number": 1, "name": "Pilot", "air_date": "2003-09-22", "runtime": 52},
        {"season": 1, "episode_number": 2, "name": "Episode Two", "air_date": "2003-09-29", "runtime": None},
        {"season": 2, "episode_number": 1, "name": "S2E1", "air_date": None, "runtime": None},
    ]


def test_fetch_series_episodes_returns_empty_when_tvdb_has_nothing(monkeypatch):
    monkeypatch.setattr(tvdb_store, "tvdb_get", lambda path, params=None: None)
    assert fetch_series_episodes("200") == []


def test_sync_tvdb_episodes_inserts_and_updates():
    db = SessionLocal()
    try:
        title = Title(media_type=MediaType.tv_show, title="No One Could Live Here", tvdb_id=200)
        db.add(title)
        db.flush()

        sync_tvdb_episodes(
            db,
            title,
            [
                {"season": 1, "episode_number": 1, "name": "Pilot", "air_date": "2003-09-22"},
                {"season": 1, "episode_number": 2, "name": "Episode Two", "air_date": None},
            ],
        )
        db.commit()

        rows = db.query(Episode).filter_by(title_id=title.id).order_by(Episode.episode_number).all()
        assert [(r.season, r.episode_number, r.name) for r in rows] == [
            (1, 1, "Pilot"),
            (1, 2, "Episode Two"),
        ]

        # re-sync with an updated name for episode 1 upserts in place, no duplicate row
        sync_tvdb_episodes(db, title, [{"season": 1, "episode_number": 1, "name": "Pilot (renamed)", "air_date": None}])
        db.commit()
        rows = db.query(Episode).filter_by(title_id=title.id).all()
        assert len(rows) == 2
        pilot = next(r for r in rows if r.episode_number == 1)
        assert pilot.name == "Pilot (renamed)"
        assert pilot.air_date is None
    finally:
        db.close()


def test_sync_tvdb_episodes_stores_positive_runtimes_and_keeps_a_known_one():
    db = SessionLocal()
    try:
        title = Title(media_type=MediaType.tv_show, title="Runtimes From TVDB", tvdb_id=202)
        db.add(title)
        db.flush()
        sync_tvdb_episodes(
            db,
            title,
            [
                {"season": 1, "episode_number": 1, "name": "A", "air_date": None, "runtime": 52},
                {"season": 1, "episode_number": 2, "name": "B", "air_date": None, "runtime": 0},
                {"season": 1, "episode_number": 3, "name": "C", "air_date": None, "runtime": 44.6},
            ],
        )
        db.commit()
        stored = {r.episode_number: r.runtime_minutes for r in db.query(Episode).filter_by(title_id=title.id)}
        assert stored == {1: 52, 2: None, 3: 45}

        # a later answer without a runtime never erases the one already known
        sync_tvdb_episodes(db, title, [{"season": 1, "episode_number": 1, "name": "A", "air_date": None}])
        db.commit()
        assert db.query(Episode).filter_by(title_id=title.id, episode_number=1).one().runtime_minutes == 52
    finally:
        db.close()


def test_sync_tvdb_episodes_ignores_unparseable_air_date(caplog):
    db = SessionLocal()
    try:
        title = Title(media_type=MediaType.tv_show, title="Whatever", tvdb_id=201)
        db.add(title)
        db.flush()

        sync_tvdb_episodes(db, title, [{"season": 1, "episode_number": 1, "name": "Ep", "air_date": "not-a-date"}])
        db.commit()

        row = db.query(Episode).filter_by(title_id=title.id).one()
        assert row.air_date is None
        assert "malformed TVDB air date 'not-a-date'" in caplog.text
    finally:
        db.close()
