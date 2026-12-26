#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/07/10 00:00:00.000000
Revised: 2026/12/26 03:30:40.787949

Shared Title resolution and normalized genres: one Genre row per name,
linked to titles through title_genres, round-tripped as list[str].
"""

import pytest

from renar_backend.catalog.titles import (
    TitleFill,
    TitleSpec,
    backfill_title_tmdb_id,
    claim_number,
    escape_like,
    find_title,
    merge_titles,
)
from renar_backend.database import SessionLocal
from renar_backend.models import Genre, MediaType, Title

pytestmark = pytest.mark.regression


# ---------------------------------------------------------------------------
# escape_like — pure-function unit tests (no DB needed)
# ---------------------------------------------------------------------------


@pytest.mark.parametrize(
    "raw, expected",
    [
        # ordinary text passes through unchanged
        ("hello", "hello"),
        # percent wildcard is escaped
        ("100%", "100\\%"),
        # underscore wildcard is escaped
        ("_type", "\\_type"),
        # backslash (the escape char itself) is doubled first
        ("a\\b", "a\\\\b"),
        # all three metacharacters in one string
        ("100% _done\\ok", "100\\% \\_done\\\\ok"),
        # empty string
        ("", ""),
        # leading/trailing wildcards
        ("%abc%", "\\%abc\\%"),
    ],
)
def test_escape_like_pure(raw, expected):
    assert escape_like(raw) == expected


def _create(client, headers, **overrides) -> dict:
    payload = {"media_type": "film", "title": "Heat"}
    payload.update(overrides)
    r = client.post("/media", json=payload, headers=headers)
    assert r.status_code == 201, r.text
    return r.json()


def test_genres_round_trip_as_list(client, alice):
    _, headers = alice
    item = _create(client, headers, genres=["Crime", "Drama"])
    assert item["genres"] == ["Crime", "Drama"]
    listed = client.get("/media", headers=headers).json()
    assert listed[0]["genres"] == ["Crime", "Drama"]


def test_genre_names_are_trimmed_and_deduplicated(client, alice):
    _, headers = alice
    item = _create(client, headers, genres=["  Drama ", "Drama", "", "Crime"])
    assert sorted(item["genres"]) == ["Crime", "Drama"]


def test_same_genre_is_one_shared_row(client, alice):
    _, headers = alice
    _create(client, headers, title="Heat", genres=["Crime", "Drama"])
    _create(client, headers, title="Se7en", genres=["Crime", "Thriller"])

    db = SessionLocal()
    try:
        assert db.query(Genre).filter(Genre.name == "Crime").count() == 1
        assert {g.name for g in db.query(Genre).all()} == {"Crime", "Drama", "Thriller"}
    finally:
        db.close()


def test_no_genres_is_empty_list(client, alice):
    _, headers = alice
    item = _create(client, headers)
    assert item["genres"] == []


def test_shared_title_reuses_genre_links(client, alice, bob):
    """Two users adding the same title share one Title row and its genres."""
    _, alice_headers = alice
    _, bob_headers = bob
    _create(client, alice_headers, tmdb_id=949, genres=["Crime"])
    item = _create(client, bob_headers, tmdb_id=949)  # no genres sent: Title already exists
    assert item["genres"] == ["Crime"]

    db = SessionLocal()
    try:
        assert db.query(Title).count() == 1
    finally:
        db.close()


def test_stats_top_genres_from_normalized_rows(client, alice):
    _, headers = alice
    _create(client, headers, title="Heat", genres=["Crime", "Drama"])
    _create(client, headers, title="Se7en", genres=["Crime"])
    s = client.get("/stats", headers=headers).json()
    assert s["top_genres"][0] == {"genre": "Crime", "count": 2}


# ---------------------------------------------------------------------------
# find_title
# ---------------------------------------------------------------------------


def test_find_title_returns_none_when_no_criteria_match(client):
    """find_title(db, mt, None, None) — all identity fields None — returns None."""
    db = SessionLocal()
    try:
        result = find_title(db, TitleSpec(MediaType.film))
        assert result is None
    finally:
        db.close()


# ---------------------------------------------------------------------------
# backfill_title_tmdb_id
# ---------------------------------------------------------------------------


def _make_unmatched(db, *, media_type=MediaType.film, title="Raw Name") -> Title:
    t = Title(media_type=media_type, tmdb_id=None, title=title, title_key="raw-name")
    db.add(t)
    db.flush()
    return t


def test_backfill_title_tmdb_id_skips_already_matched(client):
    """If the row already has a tmdb_id, backfill is a no-op (early return)."""
    db = SessionLocal()
    try:
        t = Title(media_type=MediaType.film, tmdb_id=949, title="Heat", title_key=None)
        db.add(t)
        db.flush()
        original_id = t.tmdb_id

        backfill_title_tmdb_id(db, t, 1234)

        assert t.tmdb_id == original_id  # unchanged
    finally:
        db.rollback()
        db.close()


def test_backfill_title_tmdb_id_updates_title_text_when_provided(client):
    """When the optional `title` kwarg is given, the stored title is replaced."""
    db = SessionLocal()
    try:
        t = _make_unmatched(db)
        backfill_title_tmdb_id(db, t, 100, fill=TitleFill(title="Resolved Title"))
        assert t.title == "Resolved Title"
        assert t.tmdb_id == 100
    finally:
        db.rollback()
        db.close()


def test_backfill_title_tmdb_id_handles_collision_with_existing_winner(client):
    """If another Title already owns the target tmdb_id, the two are merged."""
    db = SessionLocal()
    try:
        winner = Title(media_type=MediaType.film, tmdb_id=777, title="Winner", title_key=None)
        loser = _make_unmatched(db)
        db.add(winner)
        db.flush()

        backfill_title_tmdb_id(db, loser, 777)
        db.flush()

        # loser merged into winner — only winner survives
        assert db.query(Title).filter(Title.tmdb_id == 777).count() == 1
    finally:
        db.rollback()
        db.close()


# ---------------------------------------------------------------------------
# claim_number
# ---------------------------------------------------------------------------


@pytest.mark.parametrize("identity", ["tmdb_id", "tvdb_id"])
def test_claim_number_gives_a_title_its_number_and_name(client, identity):
    with SessionLocal() as db:
        t = _make_unmatched(db, media_type=MediaType.tv_show)
        assert claim_number(db, t, TitleSpec(MediaType.tv_show, title="Its Name", **{identity: 9999}))
        assert (getattr(t, identity), t.title, t.title_key) == (9999, "Its Name", None)


@pytest.mark.parametrize("identity", ["tmdb_id", "tvdb_id"])
def test_claim_number_leaves_a_title_alone_when_another_holds_the_number(client, identity):
    with SessionLocal() as db:
        holder = Title(media_type=MediaType.tv_show, title="Holder", **{identity: 8888})
        t = _make_unmatched(db, media_type=MediaType.tv_show)
        db.add(holder)
        db.flush()

        assert not claim_number(db, t, TitleSpec(MediaType.tv_show, title="Its Name", **{identity: 8888}))

        assert (getattr(t, identity), t.title, t.title_key) == (None, "Raw Name", "raw-name")
        assert db.query(Title).count() == 2


# ---------------------------------------------------------------------------
# merge_titles — same-id no-op
# ---------------------------------------------------------------------------


def test_merge_titles_noop_when_loser_equals_winner(client):
    """merge_titles(loser=t, winner=t) must return immediately without DB writes."""
    db = SessionLocal()
    try:
        t = Title(media_type=MediaType.film, tmdb_id=42, title="Same", title_key=None)
        db.add(t)
        db.flush()
        # Should not raise and should not touch the DB
        merge_titles(db, loser=t, winner=t)
    finally:
        db.rollback()
        db.close()
