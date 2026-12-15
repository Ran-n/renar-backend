#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 20:38:09.207997
Revised: 2026/12/10 22:01:37.060868

The catalog's TMDB write-through cache (item 85): persistence for tracked
titles, freshness window, offline fallback, typed Title columns, notifier
integration and the picture store.
"""

import base64
from datetime import date, timedelta

import pytest
from _cache_helpers import RAW_CREDITS, RAW_SEASON, RAW_TV, _png_b64, _tmdb_down, _tmdb_must_not_be_called, add_show
from _catalog_helpers import seed_title

from renar_backend.config import settings
from renar_backend.database import SessionLocal
from renar_backend.media.storage import image_path
from renar_backend.models import ExternalImage, Image, MediaType, Notification, Title, TmdbCache, utc_today
from renar_backend.social.notifier import check_new_episodes
from renar_backend.tmdb import tmdb_store


@pytest.fixture
def db():
    session = SessionLocal()
    yield session
    session.close()


def test_details_persisted_for_tracked_title(client, alice, monkeypatch, db):
    _, headers = alice
    item = add_show(client, headers, monkeypatch)

    r = client.get(f"/catalog/{item['title_id']}", headers=headers)
    assert r.status_code == 200
    body = r.json()
    assert body["show_status"] == "Returning Series"
    assert body["last_air_year"] == 2023
    assert body["tagline"] == "Trust nothing."

    row = db.query(TmdbCache).filter_by(kind="details").one()
    assert row.payload["name"] == "The Show"


def test_details_fresh_copy_served_without_fetch(client, alice, monkeypatch):
    _, headers = alice
    item = add_show(client, headers, monkeypatch)  # persisted the payload at add time

    monkeypatch.setattr(tmdb_store, "tmdb_get", _tmdb_must_not_be_called)
    r = client.get(f"/catalog/{item['title_id']}", headers=headers)
    assert r.status_code == 200
    assert r.json()["overview"] == "A show about tests."


def test_details_stale_fallback_when_tmdb_down(client, alice, monkeypatch):
    _, headers = alice
    item = add_show(client, headers, monkeypatch)

    monkeypatch.setattr(settings, "tmdb_db_cache_hours", 0)  # force refresh attempt
    monkeypatch.setattr(tmdb_store, "tmdb_get", _tmdb_down)
    r = client.get(f"/catalog/{item['title_id']}", headers=headers)
    assert r.status_code == 200
    assert r.json()["show_status"] == "Returning Series"


def test_a_title_without_a_stored_copy_is_502_when_tmdb_is_down(client, alice, monkeypatch, db):
    _, headers = alice
    title_id = seed_title(db, MediaType.tv_show, tmdb_id=999, title="The Show")  # nobody tracks it
    monkeypatch.setattr(tmdb_store, "tmdb_get", _tmdb_down)
    r = client.get(f"/catalog/{title_id}", headers=headers)
    assert r.status_code == 502
    assert db.query(TmdbCache).count() == 0


def test_add_syncs_typed_title_columns(client, alice, monkeypatch, db):
    _, headers = alice
    item = add_show(client, headers, monkeypatch)

    title = db.query(Title).one()
    assert title.overview == "A show about tests."
    assert title.tagline == "Trust nothing."
    assert title.show_status == "Returning Series"
    assert title.next_episode_air_date == date(2030, 1, 1)
    assert title.total_seasons == 2
    assert title.total_episodes == 16
    assert title.genres == ["Drama"]

    # the library list exposes them (offline-capable clients read these)
    assert item["show_status"] == "Returning Series"
    assert item["overview"] == "A show about tests."
    assert item["total_seasons"] == 2


def test_season_stale_fallback(client, alice, monkeypatch):
    _, headers = alice
    item = add_show(client, headers, monkeypatch)
    path = f"/catalog/{item['title_id']}/seasons/1"

    monkeypatch.setattr(tmdb_store, "tmdb_get", lambda path, params=None: RAW_SEASON)
    r = client.get(path, headers=headers)
    assert r.status_code == 200
    assert r.json()[0]["name"] == "Pilot"

    monkeypatch.setattr(settings, "tmdb_db_cache_hours", 0)
    monkeypatch.setattr(tmdb_store, "tmdb_get", _tmdb_down)
    r = client.get(path, headers=headers)
    assert r.status_code == 200
    assert [e["episode"] for e in r.json()] == [1, 2]


def test_credits_stale_fallback(client, alice, monkeypatch):
    _, headers = alice
    item = add_show(client, headers, monkeypatch)
    path = f"/catalog/{item['title_id']}/credits"

    monkeypatch.setattr(
        tmdb_store,
        "tmdb_get",
        lambda path, params=None: RAW_CREDITS if path.endswith("/credits") else RAW_TV,
    )
    r = client.get(path, headers=headers)
    assert r.status_code == 200
    assert r.json()["cast"][0]["name"] == "Ana Actor"

    monkeypatch.setattr(settings, "tmdb_db_cache_hours", 0)
    monkeypatch.setattr(tmdb_store, "tmdb_get", _tmdb_down)
    r = client.get(path, headers=headers)
    assert r.status_code == 200
    assert [d["name"] for d in r.json()["directors"]] == ["Cora Creator"]


def test_notifier_persists_status_and_skips_ended_shows(client, alice, monkeypatch, db):
    _, headers = alice
    add_show(client, headers, monkeypatch)

    aired = (utc_today() - timedelta(days=1)).isoformat()
    ended = {
        **RAW_TV,
        "status": "Ended",
        "next_episode_to_air": None,
        "last_episode_to_air": {"air_date": aired, "season_number": 2, "episode_number": 8, "name": "Finale"},
    }
    created = check_new_episodes(db, fetch=lambda tmdb_id: ended)
    assert created == 1  # the finale notification still goes out
    assert db.query(Notification).count() == 1
    title = db.query(Title).one()
    assert title.show_status == "Ended"
    assert title.next_episode_air_date is None

    def _fetch_forbidden(tmdb_id):
        raise AssertionError("ended shows must not be polled")

    assert check_new_episodes(db, fetch=_fetch_forbidden) == 0


def test_title_picture_stores_in_image_store(client, alice, monkeypatch, fake_tmdb, db):
    _, headers = alice
    item = add_show(client, headers, monkeypatch)
    png = base64.b64decode(_png_b64())
    fake_tmdb.bytes["/t/p/w342/p.jpg"] = png

    r = client.get(f"/images/titles/{item['title_id']}/poster?size=w342", headers=headers)
    assert r.status_code == 200
    assert r.content == png

    mapping = db.query(ExternalImage).filter_by(source="tmdb", key="w342/p.jpg").one()
    image = db.get(Image, mapping.image_id)
    assert image_path(image.hash).is_file()

    # second hit comes from the store, never from TMDB
    calls_before = len(fake_tmdb.image_calls)
    r = client.get(f"/images/titles/{item['title_id']}/poster?size=w342", headers=headers)
    assert r.status_code == 200
    assert r.content == png
    assert len(fake_tmdb.image_calls) == calls_before
