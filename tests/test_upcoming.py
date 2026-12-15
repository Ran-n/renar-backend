#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/07/12 18:10:00.000000
Revised: 2026/12/14 04:46:11.416667

/upcoming reads next-episode/release-date data straight off Title (synced
by the background pollers) instead of hitting TMDB on the request path;
these tests seed that data directly. Also covers the film-release poller.
"""

import base64
import io
from datetime import timedelta

from _catalog_helpers import catalog_title_id
from fastapi import HTTPException
from PIL import Image as PILImage

from renar_backend.database import SessionLocal
from renar_backend.models import Title, User, utc_today, utcnow
from renar_backend.social.notifier import check_upcoming_films


def _add(client, headers, **kwargs) -> dict:
    payload = {"title": "Placeholder", "status": "watching"} | kwargs
    r = client.post("/media", json=payload, headers=headers)
    assert r.status_code == 201, r.text
    return r.json()


def _set_premium(user_id: int, days: int = 30) -> None:
    db = SessionLocal()
    try:
        db.get(User, user_id).premium_until = utcnow() + timedelta(days=days)
        db.commit()
    finally:
        db.close()


def _png_b64() -> str:
    img = PILImage.new("RGB", (20, 30), (200, 30, 30))
    out = io.BytesIO()
    img.save(out, format="PNG")
    return base64.b64encode(out.getvalue()).decode()


def _set_title_for_entry(client, headers, item_id: int, **fields) -> None:
    from renar_backend.models import LibraryEntry

    db = SessionLocal()
    try:
        entry = db.get(LibraryEntry, item_id)
        for k, v in fields.items():
            setattr(entry.title_ref, k, v)
        db.commit()
    finally:
        db.close()


def test_upcoming_empty(client, alice):
    _, headers = alice
    assert client.get("/upcoming", headers=headers).json() == []


def test_upcoming_lists_tv_show_with_future_episode(client, alice):
    _, headers = alice
    show = _add(
        client,
        headers,
        media_type="tv_show",
        title="Dark",
        title_id=catalog_title_id("tv_show", 70523, "Dark"),
        status="watching",
    )
    when = utc_today() + timedelta(days=5)
    _set_title_for_entry(
        client,
        headers,
        show["id"],
        next_episode_air_date=when,
        next_episode_season=2,
        next_episode_number=3,
        next_episode_name="Ghosts",
    )
    out = client.get("/upcoming", headers=headers).json()
    assert len(out) == 1
    assert out[0]["media_type"] == "tv_show"
    assert out[0]["date"] == when.isoformat()
    assert (out[0]["season"], out[0]["episode"], out[0]["episode_name"]) == (2, 3, "Ghosts")


def test_upcoming_uses_premium_users_custom_poster(client, alice):
    user, headers = alice
    _set_premium(user["id"])
    show = _add(
        client,
        headers,
        media_type="tv_show",
        title="Dark",
        title_id=catalog_title_id("tv_show", 70523, "Dark"),
        status="watching",
    )
    _set_title_for_entry(client, headers, show["id"], next_episode_air_date=utc_today() + timedelta(days=5))

    r = client.put(f"/media/{show['id']}/poster", json={"image_b64": _png_b64()}, headers=headers)
    assert r.status_code == 200
    custom_poster_url = r.json()["poster_url"]
    assert custom_poster_url.startswith("/images/")

    out = client.get("/upcoming", headers=headers).json()
    assert len(out) == 1
    assert out[0]["poster_url"] == custom_poster_url


def test_upcoming_excludes_tv_show_with_no_or_past_episode(client, alice):
    _, headers = alice
    show = _add(
        client,
        headers,
        media_type="tv_show",
        title="Dark",
        title_id=catalog_title_id("tv_show", 70523, "Dark"),
        status="watching",
    )
    # no next_episode_air_date set at all
    assert client.get("/upcoming", headers=headers).json() == []
    _set_title_for_entry(client, headers, show["id"], next_episode_air_date=utc_today() - timedelta(days=1))
    assert client.get("/upcoming", headers=headers).json() == []


def test_upcoming_excludes_dropped_tv_show(client, alice):
    _, headers = alice
    show = _add(
        client,
        headers,
        media_type="tv_show",
        title="Dark",
        title_id=catalog_title_id("tv_show", 70523, "Dark"),
        status="dropped",
    )
    _set_title_for_entry(client, headers, show["id"], next_episode_air_date=utc_today() + timedelta(days=5))
    assert client.get("/upcoming", headers=headers).json() == []


def test_upcoming_lists_want_to_watch_film_with_future_release(client, alice):
    _, headers = alice
    film = _add(
        client,
        headers,
        media_type="film",
        title="Dune Part Three",
        title_id=catalog_title_id("film", 999, "Dune Part Three"),
        status="want_to_watch",
    )
    when = utc_today() + timedelta(days=30)
    _set_title_for_entry(client, headers, film["id"], release_date=when)
    out = client.get("/upcoming", headers=headers).json()
    assert len(out) == 1
    assert out[0]["media_type"] == "film"
    assert out[0]["date"] == when.isoformat()


def test_upcoming_excludes_already_released_or_non_want_to_watch_film(client, alice):
    _, headers = alice
    film = _add(
        client,
        headers,
        media_type="film",
        title="Old Movie",
        title_id=catalog_title_id("film", 998, "Old Movie"),
        status="want_to_watch",
    )
    _set_title_for_entry(client, headers, film["id"], release_date=utc_today() - timedelta(days=1))
    assert client.get("/upcoming", headers=headers).json() == []

    watched = _add(
        client,
        headers,
        media_type="film",
        title="Watched Movie",
        title_id=catalog_title_id("film", 997, "Watched Movie"),
        status="completed",
    )
    _set_title_for_entry(client, headers, watched["id"], release_date=utc_today() + timedelta(days=10))
    assert client.get("/upcoming", headers=headers).json() == []


def test_upcoming_status_filter(client, alice):
    _, headers = alice
    watching = _add(
        client,
        headers,
        media_type="tv_show",
        title="Dark",
        title_id=catalog_title_id("tv_show", 70523, "Dark"),
        status="watching",
    )
    _set_title_for_entry(client, headers, watching["id"], next_episode_air_date=utc_today() + timedelta(days=1))
    want = _add(
        client,
        headers,
        media_type="film",
        title="Dune Part Three",
        title_id=catalog_title_id("film", 999, "Dune Part Three"),
        status="want_to_watch",
    )
    _set_title_for_entry(client, headers, want["id"], release_date=utc_today() + timedelta(days=1))

    out = client.get("/upcoming", params={"status_filter": "watching"}, headers=headers).json()
    assert len(out) == 1
    assert out[0]["media_type"] == "tv_show"


def test_upcoming_media_type_filter(client, alice):
    _, headers = alice
    show = _add(
        client,
        headers,
        media_type="tv_show",
        title="Dark",
        title_id=catalog_title_id("tv_show", 70523, "Dark"),
        status="watching",
    )
    _set_title_for_entry(client, headers, show["id"], next_episode_air_date=utc_today() + timedelta(days=1))
    film = _add(
        client,
        headers,
        media_type="film",
        title="Dune Part Three",
        title_id=catalog_title_id("film", 999, "Dune Part Three"),
        status="want_to_watch",
    )
    _set_title_for_entry(client, headers, film["id"], release_date=utc_today() + timedelta(days=1))

    tv_out = client.get("/upcoming", params={"media_type": "tv_show"}, headers=headers).json()
    assert len(tv_out) == 1
    assert tv_out[0]["media_type"] == "tv_show"

    film_out = client.get("/upcoming", params={"media_type": "film"}, headers=headers).json()
    assert len(film_out) == 1
    assert film_out[0]["media_type"] == "film"

    assert len(client.get("/upcoming", headers=headers).json()) == 2


# ---------- film release-date poller ----------


def _fake_fetch(release_date: str):
    def fetch(tmdb_id: int) -> dict:
        return {"release_date": release_date}

    return fetch


def test_film_checker_refreshes_release_date(client, alice):
    _, headers = alice
    _add(
        client,
        headers,
        media_type="film",
        title="Dune Part Three",
        title_id=catalog_title_id("film", 999, "Dune Part Three"),
        status="want_to_watch",
    )
    new_date = (utc_today() + timedelta(days=60)).isoformat()

    db = SessionLocal()
    try:
        assert check_upcoming_films(db, fetch=_fake_fetch(new_date)) == 1
    finally:
        db.close()

    out = client.get("/upcoming", headers=headers).json()
    assert len(out) == 1
    assert out[0]["date"] == new_date


def test_film_checker_skips_already_released_film(client, alice):
    _, headers = alice
    film = _add(
        client,
        headers,
        media_type="film",
        title="Old Movie",
        title_id=catalog_title_id("film", 998, "Old Movie"),
        status="want_to_watch",
    )
    _set_title_for_entry(client, headers, film["id"], release_date=utc_today() - timedelta(days=1))

    def fail_if_called(tmdb_id: int) -> dict:
        raise AssertionError("should not poll an already-released film")

    db = SessionLocal()
    try:
        assert check_upcoming_films(db, fetch=fail_if_called) == 0
    finally:
        db.close()


def test_film_checker_survives_fetch_failure(client, alice):
    _, headers = alice
    _add(
        client,
        headers,
        media_type="film",
        title="Dune Part Three",
        title_id=catalog_title_id("film", 999, "Dune Part Three"),
        status="want_to_watch",
    )

    def broken_fetch(tmdb_id: int) -> dict:
        raise RuntimeError("TMDB down")

    db = SessionLocal()
    try:
        assert check_upcoming_films(db, fetch=broken_fetch) == 0
    finally:
        db.close()


def test_film_checker_delinks_dead_tmdb_id_on_404(client, alice):
    """A 404 from TMDB clears the tmdb_id so re-matching can pick it up."""
    _, headers = alice
    _add(
        client,
        headers,
        media_type="film",
        title="Dune Part Three",
        title_id=catalog_title_id("film", 999, "Dune Part Three"),
        status="want_to_watch",
    )

    def not_found_fetch(tmdb_id: int) -> dict:
        raise HTTPException(status_code=404, detail="Not found")

    db = SessionLocal()
    try:
        assert check_upcoming_films(db, fetch=not_found_fetch) == 0
        title = db.query(Title).filter_by(title="Dune Part Three").one()
        assert title.tmdb_id is None
    finally:
        db.close()


def test_film_released_today_is_upcoming_and_not_history(client, alice):
    """A film released today counts as upcoming (as an episode airing today does),
    and the history stops before today, so it shows in neither list twice or not at all."""
    _, headers = alice
    film = _add(
        client,
        headers,
        media_type="film",
        title="Launch Day Film",
        title_id=catalog_title_id("film", 1001, "Launch Day Film"),
        status="want_to_watch",
    )
    _set_title_for_entry(client, headers, film["id"], release_date=utc_today())
    upcoming = client.get("/upcoming", headers=headers).json()
    assert [(e["media_type"], e["days_until"]) for e in upcoming] == [("film", 0)]
    assert client.get("/upcoming/history", headers=headers).json() == []
