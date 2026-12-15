#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/13 15:35:11.618781
Revised: 2026/12/14 04:46:11.451450

Media router corners: localized titles in the library list, a concurrent
add of the same title, deriving the current episode from a watched count,
"Link to catalog" racing another request, re-setting the same episode still,
rewatch history on episodes whose watch row is gone (orphans left by older
bulk unmarks and TV Time imports), and the season/episode pairing check.
"""

import base64
import io
from datetime import timedelta

import pytest
from _catalog_helpers import catalog_title_id
from _race_helpers import commit_elsewhere, fail_commit_adding, hide_selects, integrity_error
from PIL import Image as PILImage
from sqlalchemy.exc import IntegrityError

from renar_backend.database import RequestSessionLocal, SessionLocal
from renar_backend.models import (
    Episode,
    EpisodeWatch,
    LibraryEntry,
    MediaType,
    Title,
    TmdbCache,
    User,
    WatchEvent,
    utcnow,
)
from renar_backend.routers import media


def _png_b64(color=(200, 30, 30)) -> str:
    out = io.BytesIO()
    PILImage.new("RGB", (20, 30), color).save(out, format="PNG")
    return base64.b64encode(out.getvalue()).decode()


def _add(client, headers, **fields) -> dict:
    r = client.post("/media", json=fields, headers=headers)
    assert r.status_code == 201, r.text
    return r.json()


def _set_premium(user_id: int) -> None:
    db = SessionLocal()
    try:
        db.get(User, user_id).premium_until = utcnow() + timedelta(days=30)
        db.commit()
    finally:
        db.close()


def _title_id(entry_id: int) -> int:
    db = SessionLocal()
    try:
        return db.get(LibraryEntry, entry_id).title_id
    finally:
        db.close()


# ---------------------------------------------------------------------------
# GET /media?lang=
# ---------------------------------------------------------------------------


def test_library_list_uses_cached_translations(client, alice, monkeypatch):
    _, headers = alice
    film = _add(
        client,
        headers,
        media_type="film",
        title="Spirited Away",
        title_id=catalog_title_id("film", 129, "Spirited Away"),
    )
    commit_elsewhere(
        TmdbCache(
            title_id=_title_id(film["id"]),
            kind="details",
            season=-1,
            language="es",
            payload={"title": "El viaje de Chihiro"},
        )
    )
    monkeypatch.setattr(media, "warm_title_translations", lambda ids, lang: pytest.fail("all translated"))

    (entry,) = client.get("/media", params={"lang": "es"}, headers=headers).json()

    assert (entry["title"], entry["display_title"]) == ("Spirited Away", "El viaje de Chihiro")


def test_library_list_warms_missing_translations(client, alice, monkeypatch):
    _, headers = alice
    film = _add(client, headers, media_type="film", title="Heat", title_id=catalog_title_id("film", 949, "Heat"))
    warmed = []
    monkeypatch.setattr(media, "warm_title_translations", lambda ids, lang: warmed.append((ids, lang)))

    (entry,) = client.get("/media", params={"lang": "es"}, headers=headers).json()

    assert entry["display_title"] == "Heat"
    assert warmed == [([_title_id(film["id"])], "es")]


def test_titles_without_a_tmdb_id_are_not_queued_for_translation(client, alice, monkeypatch):
    _, headers = alice
    _add(client, headers, media_type="film", title="A home video")  # typed in: nothing to translate it from
    monkeypatch.setattr(media, "warm_title_translations", lambda ids, lang: pytest.fail("nothing to warm"))
    (entry,) = client.get("/media", params={"lang": "es"}, headers=headers).json()
    assert entry["display_title"] == "A home video"


# ---------------------------------------------------------------------------
# POST /media race
# ---------------------------------------------------------------------------


def test_concurrent_add_of_the_same_title_is_a_409(client, alice):
    user, headers = alice
    (title_id,) = commit_elsewhere(Title(media_type=MediaType.film, tmdb_id=603, title="The Matrix"))
    commit_elsewhere(LibraryEntry(user_id=user["id"], title_id=title_id))  # the other request's add
    remove = hide_selects(RequestSessionLocal, LibraryEntry, times=1)  # our duplicate check ran first
    try:
        r = client.post(
            "/media", json={"media_type": "film", "title": "The Matrix", "title_id": title_id}, headers=headers
        )
    finally:
        remove()

    assert r.status_code == 409
    assert r.json()["detail"] == "You already saved this title"


def test_an_add_failing_on_another_constraint_is_raised_not_a_409(client, alice):
    _, headers = alice
    with fail_commit_adding(LibraryEntry, integrity_error()), pytest.raises(IntegrityError):
        client.post("/media", json={"media_type": "film", "title": "Ronin"}, headers=headers)


# ---------------------------------------------------------------------------
# PATCH /media/{id}
# ---------------------------------------------------------------------------


def test_watched_count_derives_the_current_episode(client, alice):
    _, headers = alice
    show = _add(
        client, headers, media_type="tv_show", title="Dark", title_id=catalog_title_id("tv_show", 70523, "Dark")
    )
    title_id = _title_id(show["id"])
    commit_elsewhere(*[Episode(title_id=title_id, season=s, episode_number=e) for s, e in [(1, 1), (1, 2), (2, 1)]])

    r = client.patch(f"/media/{show['id']}", json={"episodes_watched": 3}, headers=headers)

    assert r.status_code == 200, r.text
    assert (r.json()["current_season"], r.json()["current_episode"]) == (2, 1)


def test_watched_count_past_the_catalog_stops_at_the_last_episode(client, alice):
    _, headers = alice
    show = _add(
        client, headers, media_type="tv_show", title="Dark", title_id=catalog_title_id("tv_show", 70523, "Dark")
    )
    commit_elsewhere(Episode(title_id=_title_id(show["id"]), season=1, episode_number=1))

    r = client.patch(f"/media/{show['id']}", json={"episodes_watched": 9}, headers=headers)

    assert (r.json()["current_season"], r.json()["current_episode"]) == (1, 1)


def _unmatched_film(client, headers) -> dict:
    return _add(client, headers, media_type="film", title="Raw Import Name")


# ---------------------------------------------------------------------------
# episode stills
# ---------------------------------------------------------------------------


def test_setting_the_same_still_again_collects_nothing(client, alice, monkeypatch):
    user, headers = alice
    _set_premium(user["id"])
    show = _add(
        client, headers, media_type="tv_show", title="Dark", title_id=catalog_title_id("tv_show", 70523, "Dark")
    )
    url = f"/media/{show['id']}/episodes/1/1/still"
    first = client.put(url, json={"image_b64": _png_b64()}, headers=headers).json()
    monkeypatch.setattr(media, "gc_image", lambda image_id, db: pytest.fail("same image: nothing to collect"))

    again = client.put(url, json={"image_b64": _png_b64()}, headers=headers)

    assert again.status_code == 200
    assert again.json()["still_url"] == first["still_url"]


# ---------------------------------------------------------------------------
# rewatch history on orphaned episode events
# ---------------------------------------------------------------------------


def _show_with_orphan_events(client, headers, *ratings) -> tuple[dict, list[int]]:
    """A watched episode with rewatches whose EpisodeWatch row is then lost,
    the state older bulk unmarks and TV Time imports could leave."""
    show = _add(
        client, headers, media_type="tv_show", title="Dark", title_id=catalog_title_id("tv_show", 70523, "Dark")
    )
    db = SessionLocal()
    try:
        events = [WatchEvent(media_item_id=show["id"], season=1, episode=1, rating=r) for r in ratings]
        db.add_all(events)
        db.commit()
        ids = [e.id for e in events]
        assert db.query(EpisodeWatch).filter(EpisodeWatch.media_item_id == show["id"]).count() == 0
    finally:
        db.close()
    return show, ids


def test_undo_rewatch_of_an_orphaned_episode(client, alice):
    _, headers = alice
    show, _ = _show_with_orphan_events(client, headers, 70, 80)

    r = client.request("DELETE", f"/media/{show['id']}/rewatch", json={"season": 1, "episode": 1}, headers=headers)

    assert r.status_code == 200, r.text


def test_delete_rewatch_event_of_an_orphaned_episode(client, alice):
    _, headers = alice
    show, (first, second) = _show_with_orphan_events(client, headers, 70, 80)

    r = client.delete(f"/media/{show['id']}/rewatch-events/{second}", headers=headers)

    assert r.status_code == 200, r.text


def test_rate_rewatch_event_of_an_orphaned_episode(client, alice):
    _, headers = alice
    show, (event_id,) = _show_with_orphan_events(client, headers, 70)

    r = client.patch(f"/media/{show['id']}/rewatch-events/{event_id}", json={"rating": 95}, headers=headers)

    assert r.status_code == 200, r.text


def test_write_rating_for_an_episode_without_a_watch_row(client, alice):
    _, headers = alice
    show, (event_id,) = _show_with_orphan_events(client, headers, 60)
    db = SessionLocal()
    try:
        item = db.get(LibraryEntry, show["id"])
        media._write_rating(db, item, media.Scope(1, 1), rating=88)
        db.commit()
        assert db.get(WatchEvent, event_id).rating == 88
    finally:
        db.close()


def test_rewatch_events_need_season_and_episode_together(client, alice):
    _, headers = alice
    show = _add(
        client, headers, media_type="tv_show", title="Dark", title_id=catalog_title_id("tv_show", 70523, "Dark")
    )

    r = client.get(f"/media/{show['id']}/rewatch-events", params={"season": 1}, headers=headers)

    assert r.status_code == 422
    assert r.json()["detail"] == "season and episode must be given together"


# ---------------------------------------------------------------------------
# relinking moves the totals
# ---------------------------------------------------------------------------


def test_relinking_moves_the_entrys_rating_and_minutes(client, alice, bob):
    """The link to an existing catalog title only changes title_id, which the
    total-keeping triggers ignored."""
    user, headers = alice
    _, bob_headers = bob
    _add(
        client,
        bob_headers,
        media_type="film",
        title="Heat",
        title_id=catalog_title_id("film", 949, "Heat"),
        runtime_minutes=170,
        rating=60,
    )
    mine = _add(client, headers, media_type="film", title="Heatt", status="completed", runtime_minutes=10, rating=80)

    assert (
        client.patch(
            f"/media/{mine['id']}", json={"title_id": catalog_title_id("film", 949)}, headers=headers
        ).status_code
        == 200
    )

    ratings = client.get(
        "/media/ratings", params={"media_type": "film", "title_id": catalog_title_id("film", 949)}, headers=headers
    ).json()
    assert ratings == {"average": 70, "count": 2}
    assert client.get(f"/users/{user['id']}", headers=headers).json()["total_watch_minutes"] == 170


def test_still_of_a_film_or_a_negative_episode_rejected(client, alice):
    user, headers = alice
    _set_premium(user["id"])
    film = _add(client, headers, media_type="film", title="Heat")
    show = _add(client, headers, media_type="tv_show", title="Dark")
    body = {"artwork_id": "L2EuanBn"}  # the catalog picture /a.jpg, named by its artwork id
    for where in (f"{film['id']}/episodes/1/1", f"{show['id']}/episodes/-1/1", f"{show['id']}/episodes/1/-1"):
        assert client.put(f"/media/{where}/still", json=body, headers=headers).status_code == 422


# ---------------------------------------------------------------------------
# episode ratings of another kind, and a relink onto a title that isn't a match
# ---------------------------------------------------------------------------


def test_episode_ratings_of_a_film_are_refused(client, alice):
    _, headers = alice
    film = catalog_title_id("film", 949, "Heat")
    r = client.get("/media/episode-ratings", params={"title_id": film, "season": 1, "episode": 1}, headers=headers)
    assert (r.status_code, r.json()["detail"]) == (422, "That title is of another media type")


def test_show_episode_ratings_of_a_film_are_refused_and_an_unknown_title_is_404(client, alice):
    _, headers = alice
    film = catalog_title_id("film", 949, "Heat")
    r = client.get("/media/episode-ratings/show", params={"title_id": film}, headers=headers)
    assert (r.status_code, r.json()["detail"]) == (422, "That title is of another media type")
    r = client.get("/media/episode-ratings/show", params={"title_id": 2_000_000_000}, headers=headers)
    assert (r.status_code, r.json()["detail"]) == (404, "Not found")


def test_relink_to_a_title_that_is_not_a_catalog_match_is_422(client, alice):
    _, headers = alice
    entry = _unmatched_film(client, headers)
    (named_id,) = commit_elsewhere(Title(media_type=MediaType.film, title="Only A Name"))
    r = client.patch(f"/media/{entry['id']}", json={"title_id": named_id}, headers=headers)
    assert (r.status_code, r.json()["detail"]) == (422, "That title is not a catalog match for this entry")
