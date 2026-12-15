#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/08/18 00:00:00.000000
Revised: 2026/12/10 20:06:42.964298

retry_unmatched_titles is the periodic counterpart to tmdb_get's retry/
backoff and the raw-name-keyed import reconciliation: it's what heals a
title that's still unmatched after both of those, without requiring the
user to ever re-import or manually relink (see TODO.md).
"""

import time as _time

from _catalog_helpers import catalog_title_id

from renar_backend.database import SessionLocal
from renar_backend.models import MediaType, Title
from renar_backend.social import notifier
from renar_backend.social.notifier import Fetchers, Matchers, retry_unmatched_titles


def _add_unmatched(client, headers, **kwargs) -> dict:
    payload = {"media_type": "film", "title": "Raw Import Name"} | kwargs
    r = client.post("/media", json=payload, headers=headers)
    assert r.status_code == 201, r.text
    return r.json()


def _catalog_key(title_id: int) -> int | None:
    """The catalog (TMDB) id behind a title, None while it is unmatched."""
    with SessionLocal() as db:
        return db.get(Title, title_id).tmdb_id


def test_retry_fixes_unmatched_film(client, alice):
    _, headers = alice
    item = _add_unmatched(client, headers, media_type="film", title="Il Buono, il Brutto, il Cattivo")

    db = SessionLocal()
    try:
        n = retry_unmatched_titles(
            db,
            matchers=Matchers(
                search_movie=lambda name, year: ({"id": 429, "title": "The Good, the Bad and the Ugly"}, False)
            ),
            fetchers=Fetchers(fetch_film=lambda tmdb_id: {"poster_path": "/p.jpg", "genres": [{"name": "Western"}]}),
            pace_seconds=0,
        )
        assert n == 1
    finally:
        db.close()

    out = client.get(f"/media/{item['id']}", headers=headers).json()
    assert out["title_id"] == catalog_title_id("film", 429)
    assert out["title"] == "The Good, the Bad and the Ugly"
    assert out["poster_url"] == f"/images/titles/{out['title_id']}/poster?size=w342"


def test_retry_fixes_unmatched_show(client, alice):
    _, headers = alice
    item = _add_unmatched(client, headers, media_type="tv_show", title="Aqui no hay quien viva")

    db = SessionLocal()
    try:
        n = retry_unmatched_titles(
            db,
            matchers=Matchers(search_tv=lambda name: {"id": 501, "name": "No One Could Live Here"}),
            fetchers=Fetchers(fetch_show=lambda tmdb_id: {"number_of_episodes": 200}),
            pace_seconds=0,
        )
        assert n == 1
    finally:
        db.close()

    out = client.get(f"/media/{item['id']}", headers=headers).json()
    assert out["title_id"] == catalog_title_id("tv_show", 501)
    assert out["title"] == "No One Could Live Here"


def test_retry_leaves_entry_alone_when_still_no_match(client, alice):
    _, headers = alice
    item = _add_unmatched(client, headers, media_type="film", title="Something Truly Obscure")

    db = SessionLocal()
    try:
        n = retry_unmatched_titles(db, matchers=Matchers(search_movie=lambda name, year: (None, False)), pace_seconds=0)
        assert n == 0
    finally:
        db.close()

    out = client.get(f"/media/{item['id']}", headers=headers).json()
    assert _catalog_key(out["title_id"]) is None
    assert out["title"] == "Something Truly Obscure"


def test_retry_skips_movie_that_now_resolves_as_a_show(client, alice):
    """A media_type change isn't safe to rewrite automatically — left for
    manual relink instead of silently reclassifying the entry."""
    _, headers = alice
    item = _add_unmatched(client, headers, media_type="film", title="Ambiguous Title")

    db = SessionLocal()
    try:
        n = retry_unmatched_titles(
            db,
            matchers=Matchers(search_movie=lambda name, year: ({"id": 999, "name": "Ambiguous Title Show"}, True)),
            pace_seconds=0,
        )
        assert n == 0
    finally:
        db.close()

    out = client.get(f"/media/{item['id']}", headers=headers).json()
    assert _catalog_key(out["title_id"]) is None


def test_retry_survives_search_failure(client, alice):
    _, headers = alice
    _add_unmatched(client, headers, media_type="film", title="Whatever")

    def broken_search(name, year):
        raise RuntimeError("TMDB down")

    db = SessionLocal()
    try:
        n = retry_unmatched_titles(db, matchers=Matchers(search_movie=broken_search), pace_seconds=0)
        assert n == 0
    finally:
        db.close()


def test_retry_ignores_already_matched_titles(client, alice):
    _, headers = alice
    client.post(
        "/media",
        json={"media_type": "film", "title": "Heat", "title_id": catalog_title_id("film", 949, "Heat")},
        headers=headers,
    )

    def fail_if_called(name, year):
        raise AssertionError("should not search an already-matched title")

    db = SessionLocal()
    try:
        n = retry_unmatched_titles(db, matchers=Matchers(search_movie=fail_if_called), pace_seconds=0)
        assert n == 0
    finally:
        db.close()


def test_retry_survives_details_fetch_failure_but_keeps_the_match(client, alice):
    """Identity (tmdb_id, title) is the important part — losing the richer
    details fetch afterward shouldn't roll that back."""
    _, headers = alice
    item = _add_unmatched(client, headers, media_type="film", title="Raw Name")

    def broken_fetch(tmdb_id):
        raise RuntimeError("TMDB down")

    db = SessionLocal()
    try:
        n = retry_unmatched_titles(
            db,
            matchers=Matchers(search_movie=lambda name, year: ({"id": 111, "title": "Resolved Name"}, False)),
            fetchers=Fetchers(fetch_film=broken_fetch),
            pace_seconds=0,
        )
        assert n == 1
    finally:
        db.close()

    out = client.get(f"/media/{item['id']}", headers=headers).json()
    assert out["title_id"] == catalog_title_id("film", 111)
    assert out["title"] == "Resolved Name"


def test_retry_sleeps_between_titles_when_pace_nonzero(client, alice, monkeypatch):
    """pace_seconds > 0 calls time.sleep once per fixed title."""
    _, headers = alice
    _add_unmatched(client, headers, media_type="film", title="Test Film")

    slept = []
    monkeypatch.setattr(_time, "sleep", lambda s: slept.append(s))

    db = SessionLocal()
    try:
        n = retry_unmatched_titles(
            db,
            matchers=Matchers(search_movie=lambda name, year: ({"id": 555, "title": "Resolved Film"}, False)),
            fetchers=Fetchers(fetch_film=lambda tmdb_id: {}),
            pace_seconds=0.01,
        )
        assert n == 1
        assert slept == [0.01]
    finally:
        db.close()


def test_retry_merges_into_a_concurrently_claimed_tmdb_id(client, alice, bob):
    """If the tmdb_id this row would resolve to is already owned by a
    *different* Title (e.g. a live import just won that race), the two rows
    are duplicates of the same show — merge_titles folds this one into the
    winner instead of leaving it permanently split off (see catalog/titles.py
    and TODO.md's "unmergeable Title row" entry)."""
    _, alice_headers = alice
    _, bob_headers = bob
    client.post(
        "/media",
        json={"media_type": "film", "title_id": catalog_title_id("film", 777, "Other Title")},
        headers=bob_headers,
    )
    item = _add_unmatched(client, alice_headers, media_type="film", title="Raw Name")

    db = SessionLocal()
    try:
        n = retry_unmatched_titles(
            db,
            matchers=Matchers(search_movie=lambda name, year: ({"id": 777, "title": "Resolved Name"}, False)),
            pace_seconds=0,
        )
        assert n == 1
    finally:
        db.close()

    out = client.get(f"/media/{item['id']}", headers=alice_headers).json()
    assert out["title_id"] == catalog_title_id("film", 777)
    # winner's own title (already the canonical resolved identity) wins over
    # the loser's — same "winner's copy wins on collision" rule merge_titles
    # applies to every other field, not just genres/episodes/cache.
    assert out["title"] == "Other Title"
    db = SessionLocal()
    try:
        assert db.query(Title).filter(Title.tmdb_id == 777).count() == 1
    finally:
        db.close()


def test_retry_recovers_from_details_that_cannot_be_stored(client, alice, monkeypatch):
    """The match is saved; a database failure storing the rest must not
    poison the session for the next title."""
    _, headers = alice
    first = _add_unmatched(client, headers, title="Raw One")
    second = _add_unmatched(client, headers, title="Raw Two")
    ids = {"Raw One": 111, "Raw Two": 222}
    real, seen = notifier.store_details, []

    def first_fails(db, title, data):
        seen.append(title.tmdb_id)
        if len(seen) == 1:
            db.add(Title(media_type=MediaType.film, title="x", tmdb_id=111, title_key="x"))
            db.flush()  # unique violation
        return real(db, title, data)

    monkeypatch.setattr(notifier, "store_details", first_fails)
    with SessionLocal() as db:
        n = retry_unmatched_titles(
            db,
            matchers=Matchers(search_movie=lambda name, year: ({"id": ids[name], "title": name}, False)),
            fetchers=Fetchers(fetch_film=lambda tmdb_id: {"poster_path": "/p.jpg"}),
            pace_seconds=0,
        )
    assert n == 2
    for item, name in ((first, "Raw One"), (second, "Raw Two")):
        assert _catalog_key(client.get(f"/media/{item['id']}", headers=headers).json()["title_id"]) == ids[name]


def test_retry_goes_on_after_a_failing_match(client, alice):
    _, headers = alice
    _add_unmatched(client, headers, title="Raw One")
    _add_unmatched(client, headers, title="Raw Two")
    calls = []

    def search(name, year):
        calls.append(name)
        if len(calls) == 1:
            raise RuntimeError("TMDB down")
        return {"id": 5, "title": name}, False

    with SessionLocal() as db:
        assert (
            retry_unmatched_titles(
                db, matchers=Matchers(search_movie=search), fetchers=Fetchers(fetch_film=lambda i: {}), pace_seconds=0
            )
            == 1
        )
