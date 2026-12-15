#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/09/01
Revised: 2026/12/10 20:23:07.912211

TMDB store: titles' localized names, translations, details sync and the locale of cached answers.
"""

from datetime import date
from typing import NamedTuple

import pytest
from _catalog_helpers import catalog_title_id
from _tmdb_store_helpers import RAW_TV, _make_title, add_show
from fastapi import HTTPException, status

from renar_backend.database import SessionLocal
from renar_backend.models import MediaType, Title, TmdbCache
from renar_backend.tmdb import tmdb_store
from renar_backend.tmdb.tmdb_http import BACKDROP_BASE
from renar_backend.tmdb.tmdb_store import NO_SEASON, _parse_date, localized_titles


@pytest.fixture
def db():
    session = SessionLocal()
    yield session
    session.close()


# ---------------------------------------------------------------------------
# _parse_date
# ---------------------------------------------------------------------------


def test_parse_date_valid_iso():
    assert _parse_date("2021-06-15") == date(2021, 6, 15)


def test_parse_date_none_returns_none():
    assert _parse_date(None) is None


def test_parse_date_empty_string_returns_none():
    assert _parse_date("") is None


def test_parse_date_malformed_string_returns_none():
    """ValueError path: non-ISO string must log a warning and return None."""
    assert _parse_date("not-a-date") is None


def test_parse_date_out_of_range_returns_none():
    assert _parse_date("2021-99-99") is None


# ---------------------------------------------------------------------------
# localized_titles
# ---------------------------------------------------------------------------


def test_localized_titles_returns_empty_for_english(db):
    assert localized_titles(db, [1, 2], "en") == {}


def test_localized_titles_returns_empty_for_no_ids(db):
    assert localized_titles(db, [], "gl") == {}


def test_localized_titles_reads_name_from_cached_payload(client, alice, monkeypatch, db):
    _, headers = alice
    add_show(client, headers, monkeypatch)

    title = db.query(Title).one()
    row = TmdbCache(
        title_id=title.id,
        kind="details",
        season=NO_SEASON,
        language="es",
        payload={"name": "El Programa"},
    )
    db.add(row)
    db.commit()

    result = localized_titles(db, [title.id], "es")
    assert result == {title.id: "El Programa"}


def test_localized_titles_reads_title_field_from_film_payload(client, alice, monkeypatch, db):
    """Film payloads use the 'title' key instead of 'name'."""
    _, headers = alice
    # Add as a film via the raw DB path (faster than full API call for this edge case).
    title_obj = Title(title="The Film", media_type=MediaType.film, tmdb_id=50)
    db.add(title_obj)
    db.commit()
    db.refresh(title_obj)

    row = TmdbCache(
        title_id=title_obj.id,
        kind="details",
        season=NO_SEASON,
        language="gl",
        payload={"title": "A Película"},
    )
    db.add(row)
    db.commit()

    result = localized_titles(db, [title_obj.id], "gl")
    assert result == {title_obj.id: "A Película"}


def test_localized_titles_ignores_payload_without_name_or_title(client, alice, monkeypatch, db):
    _, headers = alice
    add_show(client, headers, monkeypatch)

    title = db.query(Title).one()
    row = TmdbCache(
        title_id=title.id,
        kind="details",
        season=NO_SEASON,
        language="pt",
        payload={"overview": "No name field here"},
    )
    db.add(row)
    db.commit()

    result = localized_titles(db, [title.id], "pt")
    assert result == {}


# ---------------------------------------------------------------------------
# warm_title_translations
# ---------------------------------------------------------------------------


def test_warm_title_translations_creates_locale_cache_row(client, alice, monkeypatch):
    _, headers = alice
    add_show(client, headers, monkeypatch)

    db_check = SessionLocal()
    try:
        title_id = db_check.query(Title).one().id
    finally:
        db_check.close()

    spanish_payload = {**RAW_TV, "name": "El Programa"}
    monkeypatch.setattr(tmdb_store, "tmdb_get", lambda path, params=None: spanish_payload)

    tmdb_store.warm_title_translations([title_id], "es")

    db_check = SessionLocal()
    try:
        row = db_check.query(TmdbCache).filter_by(title_id=title_id, kind="details", language="es").first()
        assert row is not None
        assert row.payload.get("name") == "El Programa"
    finally:
        db_check.close()


def test_warm_title_translations_skips_on_http_exception(client, alice, monkeypatch):
    """HTTPException during warm-up must be swallowed with a warning, not raised."""
    _, headers = alice
    add_show(client, headers, monkeypatch)

    db_check = SessionLocal()
    try:
        title_id = db_check.query(Title).one().id
    finally:
        db_check.close()

    def _tmdb_down(path, params=None):
        raise HTTPException(status_code=status.HTTP_502_BAD_GATEWAY, detail="TMDB down")

    monkeypatch.setattr(tmdb_store, "tmdb_get", _tmdb_down)
    # Must not raise.
    tmdb_store.warm_title_translations([title_id], "es")


def test_warm_title_translations_ignores_title_without_tmdb_id(client, alice, monkeypatch, db):
    """Titles with no tmdb_id must be silently skipped."""
    _, headers = alice
    # Register a title without tmdb_id.
    r = client.post(
        "/media",
        json={"media_type": "tv_show", "title": "No TMDB"},
        headers=headers,
    )
    assert r.status_code == 201
    title_id = db.query(Title).one().id

    called = []
    monkeypatch.setattr(tmdb_store, "tmdb_get", lambda *a, **kw: called.append(a) or RAW_TV)
    tmdb_store.warm_title_translations([title_id], "es")
    assert not called


# ---------------------------------------------------------------------------
# sync_title_details edge paths
# ---------------------------------------------------------------------------


def test_sync_title_details_sets_original_title(db):
    title = _make_title(db)
    tmdb_store.sync_title_details(db, title, {"original_name": "Оригинал"})
    assert title.original_title == "Оригинал"


def test_sync_title_details_original_title_from_film_key(db):
    title = _make_title(db, media_type=MediaType.film)
    tmdb_store.sync_title_details(db, title, {"original_title": "Original Title"})
    assert title.original_title == "Original Title"


def test_sync_title_details_sets_imdb_id_from_top_level(db):
    title = _make_title(db)
    tmdb_store.sync_title_details(db, title, {"imdb_id": "tt1234567"})
    assert title.imdb_id == "tt1234567"


def test_sync_title_details_sets_imdb_id_from_external_ids(db):
    title = _make_title(db)
    tmdb_store.sync_title_details(db, title, {"external_ids": {"imdb_id": "tt9876543"}})
    assert title.imdb_id == "tt9876543"


def test_sync_title_details_sets_wikidata_id(db):
    title = _make_title(db)
    tmdb_store.sync_title_details(db, title, {"external_ids": {"wikidata_id": "Q123456"}})
    assert title.wikidata_id == "Q123456"


def test_sync_title_details_sets_backdrop_url(db):
    title = _make_title(db)
    tmdb_store.sync_title_details(db, title, {"backdrop_path": "/back.jpg"})
    assert title.backdrop_url == f"{BACKDROP_BASE}/back.jpg"


def test_sync_title_details_tv_runtime_from_last_episode_to_air(db):
    """When episode_run_time is empty, runtime falls back to last_episode_to_air."""
    title = _make_title(db)
    data = {
        "episode_run_time": [],
        "last_episode_to_air": {"runtime": 47},
    }
    tmdb_store.sync_title_details(db, title, data)
    assert title.runtime_minutes == 47


def test_sync_title_details_tvdb_id_collision_keeps_existing(db):
    """An IntegrityError from a conflicting tvdb_id must be caught; the
    existing tvdb_id must remain unchanged on the colliding title."""
    # Title A owns tvdb_id=42.
    title_a = Title(title="A", media_type=MediaType.tv_show, tmdb_id=10, tvdb_id=42)
    db.add(title_a)
    db.commit()

    # Title B has no tvdb_id yet.
    title_b = Title(title="B", media_type=MediaType.tv_show, tmdb_id=20)
    db.add(title_b)
    db.commit()
    db.refresh(title_b)

    # Syncing external_ids.tvdb_id=42 onto Title B must hit the IntegrityError
    # catch block and leave title_b.tvdb_id as None.
    data = {"external_ids": {"tvdb_id": 42}}
    tmdb_store.sync_title_details(db, title_b, data)
    db.refresh(title_b)
    assert title_b.tvdb_id is None


# ---------------------------------------------------------------------------
# cached_tmdb locale param (line 238)
# ---------------------------------------------------------------------------


def test_cached_tmdb_adds_locale_param_for_non_english_language(client, alice, monkeypatch):
    """Language codes in TMDB_LOCALE must appear as a 'language' query param."""
    _, headers = alice
    add_show(client, headers, monkeypatch)  # stores "en" details cache

    captured: dict = {}

    def fake_tmdb_get(path, params=None):
        captured.update(params or {})
        return {**RAW_TV, "name": "El Programa"}

    monkeypatch.setattr(tmdb_store, "tmdb_get", fake_tmdb_get)
    # "es" details not cached → cached_tmdb will call tmdb_get with locale param.
    r = client.get(f"/catalog/{catalog_title_id('tv_show', 100)}", params={"language": "es"}, headers=headers)
    assert r.status_code == 200
    assert captured.get("language") == "es-ES"


def test_cached_tmdb_no_locale_for_unmapped_language(client, alice, monkeypatch):
    """Language codes not in TMDB_LOCALE must not add a 'language' param."""
    _, headers = alice
    add_show(client, headers, monkeypatch)

    captured: dict = {}

    def fake_tmdb_get(path, params=None):
        captured.update(params or {})
        return RAW_TV

    monkeypatch.setattr(tmdb_store, "tmdb_get", fake_tmdb_get)
    r = client.get(f"/catalog/{catalog_title_id('tv_show', 100)}", params={"language": "eo"}, headers=headers)
    assert r.status_code == 200
    assert "language" not in captured


class _Harness(NamedTuple):
    client: object
    alice: tuple
    monkeypatch: object
    db: object


def _cached_details(harness: _Harness, payload: dict, language: str) -> int:
    """A show with one cached details payload in `language`; returns its title id."""
    _, headers = harness.alice
    add_show(harness.client, headers, harness.monkeypatch)
    title = harness.db.query(Title).one()
    harness.db.add(TmdbCache(title_id=title.id, kind="details", season=NO_SEASON, language=language, payload=payload))
    harness.db.commit()
    return title.id


def test_localized_titles_falls_back_to_name_when_title_is_blank(client, alice, monkeypatch, db):
    title_id = _cached_details(_Harness(client, alice, monkeypatch, db), {"title": "", "name": "Lo Show"}, "it")
    assert localized_titles(db, [title_id], "it") == {title_id: "Lo Show"}


def test_localized_titles_prefers_title_over_name(client, alice, monkeypatch, db):
    title_id = _cached_details(_Harness(client, alice, monkeypatch, db), {"title": "Il Titolo", "name": "Altro"}, "it")
    assert localized_titles(db, [title_id], "it") == {title_id: "Il Titolo"}


def test_localized_titles_skips_a_payload_whose_title_and_name_are_both_blank(client, alice, monkeypatch, db):
    title_id = _cached_details(_Harness(client, alice, monkeypatch, db), {"title": "", "name": ""}, "it")
    assert localized_titles(db, [title_id], "it") == {}
