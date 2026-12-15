#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/07/18 22:40:40.143841
Revised: 2026/12/10 20:06:42.937788

resync_tmdb_metadata is the only background job that revisits a tracked
title regardless of watch status — check_new_episodes/check_upcoming_films
both permanently stop polling once a show is dropped/ended or a film is
released, so a title's poster/backdrop could otherwise go stale forever.
"""

from _catalog_helpers import catalog_title_id
from fastapi import HTTPException

from renar_backend.database import SessionLocal
from renar_backend.models import Title
from renar_backend.social import notifier
from renar_backend.social.notifier import resync_tmdb_metadata


def _add(client, headers, **kwargs) -> dict:
    payload = {"title": "Placeholder", "status": "watching"} | kwargs
    r = client.post("/media", json=payload, headers=headers)
    assert r.status_code == 201, r.text
    return r.json()


def _fake_fetch(poster_path: str):
    def fetch(tmdb_id: int) -> dict:
        return {"poster_path": poster_path}

    return fetch


def _stored_poster(title_id: int) -> str:
    """The catalog poster the resync stored on the title (the API answers with a picture route)."""
    with SessionLocal() as db:
        return db.get(Title, title_id).poster_url


def test_resync_refreshes_poster_for_completed_show(client, alice):
    _, headers = alice
    _add(
        client,
        headers,
        media_type="tv_show",
        title="Dark",
        title_id=catalog_title_id("tv_show", 70523, "Dark"),
        status="completed",
    )

    db = SessionLocal()
    try:
        n = resync_tmdb_metadata(
            db, fetch_show=_fake_fetch("/new-poster.jpg"), fetch_film=_fake_fetch("/unused.jpg"), pace_seconds=0
        )
        assert n == 1
    finally:
        db.close()

    out = client.get("/media", headers=headers).json()
    assert _stored_poster(out[0]["title_id"]).endswith("/new-poster.jpg")
    assert out[0]["poster_url"] == f"/images/titles/{out[0]['title_id']}/poster?size=w342"


def test_resync_refreshes_poster_for_dropped_film(client, alice):
    _, headers = alice
    _add(
        client,
        headers,
        media_type="film",
        title="Old Movie",
        title_id=catalog_title_id("film", 998, "Old Movie"),
        status="dropped",
    )

    db = SessionLocal()
    try:
        n = resync_tmdb_metadata(
            db, fetch_show=_fake_fetch("/unused.jpg"), fetch_film=_fake_fetch("/updated-poster.jpg"), pace_seconds=0
        )
        assert n == 1
    finally:
        db.close()

    out = client.get("/media", headers=headers).json()
    assert _stored_poster(out[0]["title_id"]).endswith("/updated-poster.jpg")
    assert out[0]["poster_url"] == f"/images/titles/{out[0]['title_id']}/poster?size=w342"


def test_resync_survives_fetch_failure(client, alice):
    _, headers = alice
    _add(
        client,
        headers,
        media_type="tv_show",
        title="Dark",
        title_id=catalog_title_id("tv_show", 70523, "Dark"),
        status="watching",
    )

    def broken_fetch(tmdb_id: int) -> dict:
        raise RuntimeError("TMDB down")

    db = SessionLocal()
    try:
        n = resync_tmdb_metadata(db, fetch_show=broken_fetch, fetch_film=broken_fetch, pace_seconds=0)
        assert n == 0
    finally:
        db.close()


def test_resync_delinks_dead_tmdb_id_on_404(client, alice):
    _, headers = alice
    _add(
        client,
        headers,
        media_type="tv_show",
        title="Dark",
        title_id=catalog_title_id("tv_show", 70523, "Dark"),
        status="watching",
    )

    def not_found_fetch(tmdb_id: int) -> dict:
        raise HTTPException(status_code=404, detail="Not found on TMDB")

    db = SessionLocal()
    try:
        n = resync_tmdb_metadata(db, fetch_show=not_found_fetch, fetch_film=not_found_fetch, pace_seconds=0)
        assert n == 0
        title = db.query(Title).filter_by(title="Dark").one()
        assert title.tmdb_id is None
    finally:
        db.close()


def test_resync_skips_untracked_title(client, alice):
    _, headers = alice
    # no library entries created at all
    db = SessionLocal()
    try:

        def fail_if_called(tmdb_id: int) -> dict:
            raise AssertionError("should not fetch anything for an empty library")

        n = resync_tmdb_metadata(db, fetch_show=fail_if_called, fetch_film=fail_if_called, pace_seconds=0)
        assert n == 0
    finally:
        db.close()


def test_resync_sleeps_between_titles_when_pace_nonzero(client, alice, monkeypatch):
    """pace_seconds > 0 must call time.sleep once per refreshed title."""
    _, headers = alice
    _add(
        client,
        headers,
        media_type="tv_show",
        title="Dark",
        title_id=catalog_title_id("tv_show", 70523, "Dark"),
        status="watching",
    )

    import time as _time

    slept = []
    monkeypatch.setattr(_time, "sleep", lambda s: slept.append(s))

    db = SessionLocal()
    try:
        n = resync_tmdb_metadata(
            db,
            fetch_show=_fake_fetch("/poster.jpg"),
            fetch_film=_fake_fetch("/unused.jpg"),
            pace_seconds=0.05,
        )
        assert n == 1
        assert slept == [0.05]
    finally:
        db.close()


def test_resync_goes_on_after_a_failing_title(client, alice, monkeypatch):
    _, headers = alice
    _add(client, headers, media_type="tv_show", title="Dark", title_id=catalog_title_id("tv_show", 70523, "Dark"))
    _add(client, headers, media_type="film", title="Heat", title_id=catalog_title_id("film", 949, "Heat"))
    real, seen = notifier.store_details, []

    def first_fails(db, title, data):
        seen.append(title.id)
        if len(seen) == 1:
            raise ValueError("malformed payload")
        return real(db, title, data)

    monkeypatch.setattr(notifier, "store_details", first_fails)
    with SessionLocal() as db:
        fetch = _fake_fetch("/p.jpg")
        assert resync_tmdb_metadata(db, fetch_show=fetch, fetch_film=fetch, pace_seconds=0) == 1
    assert len(seen) == 2
