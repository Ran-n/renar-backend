#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/23 12:42:47.582592
Revised: 2026/12/23 18:34:40.261053

POST /media saves the entry with its edition, first watch and rating, or nothing
(routers/media.py, create_media): a failure in any of them leaves no entry, so the
retry isn't refused as a duplicate and the rating it carries isn't lost.
"""

import pytest
from _media_helpers import _create
from _race_helpers import fail_commit_adding, integrity_error
from sqlalchemy.exc import IntegrityError

from renar_backend.database import SessionLocal
from renar_backend.models import Episode, LibraryEntry, MediaType, Title, WatchEvent, utc_today
from renar_backend.routers import media

pytestmark = pytest.mark.regression

_HEAT = {"media_type": "film", "title": "Heat", "status": "completed"}


def _counts() -> tuple[int, int]:
    with SessionLocal() as db:
        return db.query(LibraryEntry).count(), db.query(WatchEvent).count()


def test_a_first_watch_that_cannot_be_saved_leaves_no_entry(client, alice):
    _, headers = alice
    with fail_commit_adding(WatchEvent, integrity_error()), pytest.raises(IntegrityError):
        client.post("/media", json=_HEAT, headers=headers)
    assert _counts() == (0, 0)

    retry = client.post("/media", json=_HEAT | {"rating": 80}, headers=headers)

    assert (retry.status_code, retry.json()["rating"]) == (201, 80)
    assert _counts() == (1, 1)


def test_a_rating_that_cannot_be_saved_leaves_no_entry(client, alice, monkeypatch):
    def refuse(*_args, **_kwargs):
        raise RuntimeError("the database went away")

    monkeypatch.setattr(media, "_write_rating", refuse)
    with pytest.raises(RuntimeError, match="went away"):
        client.post("/media", json=_HEAT | {"rating": 80}, headers=alice[1])
    assert _counts() == (0, 0)


def test_a_finished_show_whose_rating_cannot_be_saved_leaves_no_entry(client, alice, monkeypatch):
    with SessionLocal() as db:
        show = Title(media_type=MediaType.tv_show, tmdb_id=1396, title="Breaking Bad", total_seasons=1)
        db.add(show)
        db.flush()
        db.add(Episode(title_id=show.id, season=1, episode_number=1, air_date=utc_today()))
        db.commit()
        title_id = show.id
    monkeypatch.setattr(media, "sync_show_episodes", lambda db, title, deadline=None: None)
    monkeypatch.setattr(media, "_write_rating", lambda *_args, **_kwargs: 1 / 0)
    body = {"media_type": "tv_show", "title": "Breaking Bad", "title_id": title_id, "status": "completed", "rating": 80}
    with pytest.raises(ZeroDivisionError):
        client.post("/media", json=body, headers=alice[1])
    assert _counts() == (0, 0)


def test_the_catalog_is_asked_before_anything_is_written(client, alice, monkeypatch):
    """The network calls run with no entry written and no transaction left open."""
    with SessionLocal() as db:
        show = Title(media_type=MediaType.tv_show, tmdb_id=1396, title="Breaking Bad", total_seasons=1)
        db.add(show)
        db.flush()
        db.add(Episode(title_id=show.id, season=1, episode_number=1, air_date=utc_today()))
        db.commit()
        title_id = show.id
    seen = []

    def synced(db, title, deadline=None):
        seen.append((title.id, [row for row in db.new if isinstance(row, LibraryEntry)], _counts()))
        db.commit()

    monkeypatch.setattr(media, "sync_show_episodes", synced)
    entry = _create(client, alice[1], media_type="tv_show", title="Breaking Bad", title_id=title_id, status="completed")

    assert seen == [(title_id, [], (0, 0))]
    assert entry["episodes_watched"] == 1


def test_a_duplicate_is_refused_before_the_catalog_is_asked(client, alice, monkeypatch):
    _create(client, alice[1], **_HEAT)
    monkeypatch.setattr(media, "_fetch_for_entry", lambda *_a, **_k: pytest.fail("asked the catalog"))
    r = client.post("/media", json=_HEAT, headers=alice[1])
    assert (r.status_code, r.json()["detail"]) == (409, "You already saved this title")
