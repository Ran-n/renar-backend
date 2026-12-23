#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 09:18:09.570221
Revised: 2026/12/23 18:34:40.385916

Where each watch date comes from (item 61): every way of marking records its
origin, bulk and assumed dates stay out of the activity stats, TV Time films
get their date, and a Renar export restores watch events and their origins.
"""

import io
import json
from datetime import UTC, date, datetime

import py7zr
import pytest
from _catalog_helpers import catalog_title_id
from test_renar_import import _download_export, _register_and_login, _wait_for_ready

from renar_backend.database import SessionLocal
from renar_backend.models import DateOrigin, Episode, EpisodeWatch, LibraryEntry, WatchEvent
from renar_backend.users import export_format, tvtime_import

pytestmark = pytest.mark.regression


def _show(client, headers, total: int = 3) -> dict:
    r = client.post(
        "/media", json={"media_type": "tv_show", "title": "Origin", "total_episodes": total}, headers=headers
    )
    assert r.status_code == 201, r.text
    return r.json()


def _film(client, headers, status: str = "want_to_watch") -> dict:
    r = client.post("/media", json={"media_type": "film", "title": "Origin Film", "status": status}, headers=headers)
    assert r.status_code == 201, r.text
    return r.json()


def _origins(item_id: int) -> dict[tuple, str | None]:
    """Each episode's and event's origin, keyed by (kind, season, episode, n)."""
    db = SessionLocal()
    try:
        out: dict[tuple, str | None] = {}
        for w in db.query(EpisodeWatch).filter(EpisodeWatch.media_item_id == item_id).order_by(EpisodeWatch.id):
            out[("episode", w.season, w.episode)] = w.date_origin.value if w.date_origin else None
        for e in db.query(WatchEvent).filter(WatchEvent.media_item_id == item_id).order_by(WatchEvent.id):
            out.setdefault(("event", e.season, e.episode), None)
            out[("event", e.season, e.episode)] = e.date_origin.value if e.date_origin else None
        return out
    finally:
        db.close()


def _set_origin(item_id: int, origin: DateOrigin | None) -> None:
    db = SessionLocal()
    try:
        for row in db.query(EpisodeWatch).filter(EpisodeWatch.media_item_id == item_id).all():
            row.date_origin = origin
        db.commit()
    finally:
        db.close()


def test_a_single_episode_mark_is_marked(client, alice):
    _, headers = alice
    show = _show(client, headers)
    client.put(f"/media/{show['id']}/episodes/1/1", json={"watched": True}, headers=headers)
    assert _origins(show["id"])[("episode", 1, 1)] == "marked"


def test_a_bulk_request_of_several_episodes_is_bulk(client, alice):
    _, headers = alice
    show = _show(client, headers)
    client.post(
        f"/media/{show['id']}/episodes/bulk", json={"season": 1, "episodes": [1, 2], "watched": True}, headers=headers
    )
    origins = _origins(show["id"])
    assert origins[("episode", 1, 1)] == "bulk"
    assert origins[("episode", 1, 2)] == "bulk"


def test_a_bulk_request_of_one_episode_is_marked(client, alice):
    _, headers = alice
    show = _show(client, headers)
    client.post(
        f"/media/{show['id']}/episodes/bulk", json={"season": 1, "episodes": [1], "watched": True}, headers=headers
    )
    assert _origins(show["id"])[("episode", 1, 1)] == "marked"


def test_a_show_set_to_completed_is_bulk(client, alice):
    _, headers = alice
    show = _show(client, headers, total=2)
    with SessionLocal() as db:
        title_id = db.get(LibraryEntry, show["id"]).title_id
        db.add_all(Episode(title_id=title_id, season=1, episode_number=n, air_date=date(2020, 1, n)) for n in (1, 2))
        db.commit()
    client.patch(f"/media/{show['id']}", json={"status": "completed"}, headers=headers)
    origins = _origins(show["id"])
    assert len(origins) == 4  # two episode rows and their two events
    assert set(origins.values()) == {"bulk"}


def test_a_film_completed_is_marked_and_a_rewatch_is_marked(client, alice):
    _, headers = alice
    film = _film(client, headers, status="completed")
    client.post(f"/media/{film['id']}/rewatch", json={}, headers=headers)
    assert set(_origins(film["id"]).values()) == {"marked"}


def test_a_date_given_on_a_mark_is_edited(client, alice):
    _, headers = alice
    show = _show(client, headers)
    client.put(
        f"/media/{show['id']}/episodes/1/1",
        json={"watched": True, "watched_at": "2015-06-01T20:00:00+00:00"},
        headers=headers,
    )
    assert _origins(show["id"])[("episode", 1, 1)] == "edited"


def test_a_date_correction_is_edited(client, alice):
    _, headers = alice
    film = _film(client, headers, status="completed")
    client.patch(f"/media/{film['id']}/watch-date", json={"watched_at": "2015-06-01T20:00:00+00:00"}, headers=headers)
    assert set(_origins(film["id"]).values()) == {"edited"}


def test_stats_leave_bulk_and_assumed_out_of_the_activity_but_not_the_totals(client, alice):
    _, headers = alice
    show = _show(client, headers)
    client.post(
        f"/media/{show['id']}/episodes/bulk", json={"season": 1, "episodes": [1, 2], "watched": True}, headers=headers
    )
    body = client.get("/stats", headers=headers).json()
    assert body["activity_by_weekday"] == {}
    assert body["episodes_last_7_days"] == 0
    assert body["episodes_watched"] == 2
    assert body["total_watch_minutes"] > 0


def test_stats_count_unknown_origins_as_before(client, alice):
    _, headers = alice
    show = _show(client, headers)
    client.put(f"/media/{show['id']}/episodes/1/1", json={"watched": True}, headers=headers)
    _set_origin(show["id"], None)
    body = client.get("/stats", headers=headers).json()
    assert body["episodes_last_7_days"] == 1


def test_the_diary_and_the_event_list_return_the_origin(client, alice):
    _, headers = alice
    film = _film(client, headers, status="completed")
    events = client.get(f"/media/{film['id']}/rewatch-events", headers=headers).json()
    assert events[0]["date_origin"] == "marked"
    diary = client.get("/diary", headers=headers).json()
    assert diary[0]["date_origin"] == "marked"


def test_a_tv_time_film_gets_its_file_date_once(client, alice):
    _, headers = alice
    film = _film(client, headers, status="completed")
    with SessionLocal() as db:
        db.query(WatchEvent).filter(WatchEvent.media_item_id == film["id"]).delete()
        db.commit()
    when = datetime(2014, 3, 3, 21, 0, tzinfo=UTC)
    tvtime_import._stamp_film_watch(film["id"], when, DateOrigin.imported)
    tvtime_import._stamp_film_watch(film["id"], datetime(2019, 1, 1, tzinfo=UTC), DateOrigin.imported)
    with SessionLocal() as db:
        events = db.query(WatchEvent).filter(WatchEvent.media_item_id == film["id"]).all()
        assert [(e.watched_at, e.date_origin) for e in events] == [(when, DateOrigin.imported)]
        assert db.get(LibraryEntry, film["id"]).last_watched_at == when


def test_a_tv_time_film_without_a_date_is_assumed(client, alice):
    _, headers = alice
    film = _film(client, headers, status="completed")
    with SessionLocal() as db:
        db.query(WatchEvent).filter(WatchEvent.media_item_id == film["id"]).delete()
        db.commit()
    watched_at, origin = tvtime_import._dated(None)
    assert origin == DateOrigin.assumed
    tvtime_import._stamp_film_watch(film["id"], watched_at, origin)
    with SessionLocal() as db:
        assert (
            db.query(WatchEvent).filter(WatchEvent.media_item_id == film["id"]).one().date_origin == DateOrigin.assumed
        )


def test_dated_keeps_a_file_date_and_marks_it_imported():
    when = datetime(2020, 2, 2, tzinfo=UTC)
    assert tvtime_import._dated(when) == (when, DateOrigin.imported)


def _event_rows(user_id: int) -> list[tuple]:
    """Every watch event of one user's library, as comparable tuples."""
    with SessionLocal() as db:
        rows = (
            db.query(WatchEvent)
            .join(LibraryEntry, LibraryEntry.id == WatchEvent.media_item_id)
            .filter(LibraryEntry.user_id == user_id)
            .all()
        )
        return sorted((e.season, e.episode, e.watched_at, e.rating, e.is_initial, e.date_origin) for e in rows)


def test_renar_export_round_trips_watch_events_with_their_origin(client, alice):
    alice_user, headers = alice
    show = _show(client, headers, total=2)
    client.put(f"/media/{show['id']}/episodes/1/1", json={"watched": True, "rating": 70}, headers=headers)
    client.post(
        f"/media/{show['id']}/episodes/bulk", json={"season": 1, "episodes": [2], "watched": True}, headers=headers
    )
    client.post(f"/media/{show['id']}/rewatch", json={"season": 1, "episode": 1}, headers=headers)
    before = _event_rows(alice_user["id"])
    assert len(before) == 3
    archive = _download_export(client, headers)
    dana = _register_and_login(client, "dana_origin")
    r = client.post(
        "/import",
        files={"file": ("renar-export.7z", archive, "application/x-7z-compressed")},
        headers=dana,
    )
    assert r.status_code == 202, r.text
    assert _wait_for_ready(client, dana)["error"] is None
    dana_user = client.get("/auth/me", headers=dana).json()
    after = _event_rows(dana_user["id"])
    assert [row[:5] for row in after] == [row[:5] for row in before]
    assert {row[5] for row in after} == {DateOrigin.imported}, "only this server's own taps are marked"


def _library_archive(rows: list[dict]) -> bytes:
    buf = io.BytesIO()
    with py7zr.SevenZipFile(buf, "w") as zf:
        zf.writestr(json.dumps(export_format.manifest()), export_format.MANIFEST)
        zf.writestr("{}", "profile.json")
        zf.writestr(json.dumps(rows), "library.json")
    return buf.getvalue()


def test_an_import_twice_adds_no_watch_event_twice(client, alice):
    _, headers = alice
    row = {
        "source": "films",
        "title": "Twice",
        "ref": "960",
        "status": "completed",
        "watch_events": [
            {
                "season": None,
                "episode": None,
                "rating": 60,
                "watched_at": "2016-05-05T10:00:00+00:00",
                "is_first_watch": True,
                "date_origin": "imported",
            },
            {
                "season": None,
                "episode": None,
                "rating": None,
                "watched_at": "2017-05-05T10:00:00+00:00",
                "is_first_watch": False,
                "date_origin": "bogus",
            },
        ],
    }
    for _ in range(2):
        r = client.post(
            "/import", files={"file": ("x.7z", _library_archive([row]), "application/x-7z-compressed")}, headers=headers
        )
        assert r.status_code == 202, r.text
        assert _wait_for_ready(client, headers)["error"] is None
    item = client.get(f"/media/by-title/{catalog_title_id('film', 960)}", headers=headers).json()
    events = client.get(f"/media/{item['id']}/rewatch-events", headers=headers).json()
    assert len(events) == 2
    origins = sorted([(e["date_origin"] is None, e["date_origin"] or "") for e in events])
    assert (False, "imported") in origins
    assert (True, "") in origins


def test_two_watches_of_one_moment_both_survive_an_import_and_a_second_one_adds_none(client, alice):
    """Regression: a real TV Time library re-imported from its Renar export lost 4 of 828
    watch events, because two rewatches stamped with the same moment counted as one."""
    _, headers = alice
    same_moment = {"season": 1, "episode": 1, "rating": None, "watched_at": "2021-05-26T09:44:21+00:00"}
    row = {
        "source": "series",
        "title": "Same Moment",
        "ref": "961",
        "status": "watching",
        "episode_watches": [{"season": 1, "episode": 1, "watched_at": "2021-05-26T09:44:21+00:00"}],
        "watch_events": [{**same_moment, "is_first_watch": False}, {**same_moment, "is_first_watch": False}],
    }
    for _ in range(2):
        r = client.post(
            "/import", files={"file": ("x.7z", _library_archive([row]), "application/x-7z-compressed")}, headers=headers
        )
        assert r.status_code == 202, r.text
        assert _wait_for_ready(client, headers)["error"] is None
    item = client.get(
        f"/media/by-title/{catalog_title_id('tv_show', 961)}",
        headers=headers,
    ).json()
    scope = {"season": 1, "episode": 1}
    events = client.get(f"/media/{item['id']}/rewatch-events", params=scope, headers=headers).json()
    assert len(events) == 2
