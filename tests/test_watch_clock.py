#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 08:58:18.777643
Revised: 2026/12/01 10:28:46.474904

The caller's clock on each watch (item 59): the X-UTC-Offset header is
stored with every watch row the five watch endpoints make, an invalid value
is ignored, and GET /stats and GET /diary count each watch on its own local
day.
"""

from datetime import UTC, date, datetime, timedelta

import pytest

from renar_backend.database import SessionLocal
from renar_backend.models import Episode, EpisodeWatch, LibraryEntry, WatchEvent
from renar_backend.routers import _client_clock
from renar_backend.routers._client_clock import client_utc_offset
from renar_backend.routers.stats import _streaks

pytestmark = pytest.mark.regression


def _show(client, headers, **overrides) -> dict:
    payload = {"media_type": "tv_show", "title": "Clock", "total_episodes": 3}
    payload.update(overrides)
    r = client.post("/media", json=payload, headers=headers)
    assert r.status_code == 201, r.text
    return r.json()


def _film(client, headers, status: str = "completed") -> dict:
    r = client.post(
        "/media",
        json={"media_type": "film", "title": "Clock Film", "status": status},
        headers=headers,
    )
    assert r.status_code == 201, r.text
    return r.json()


def _with_clock(headers: dict, value: str) -> dict:
    return {**headers, "X-UTC-Offset": value}


def _watch_rows(item_id: int) -> tuple[list[EpisodeWatch], list[WatchEvent]]:
    db = SessionLocal()
    try:
        episodes = db.query(EpisodeWatch).filter(EpisodeWatch.media_item_id == item_id).all()
        events = db.query(WatchEvent).filter(WatchEvent.media_item_id == item_id).all()
        for row in (*episodes, *events):
            db.expunge(row)
        return episodes, events
    finally:
        db.close()


def _set_clock(item_id: int, when: datetime, offset: int | None) -> None:
    """Make the item's first episode watch happen at `when`, with `offset`."""
    db = SessionLocal()
    try:
        watch = db.query(EpisodeWatch).filter(EpisodeWatch.media_item_id == item_id).order_by(EpisodeWatch.id).first()
        watch.watched_at = when
        watch.utc_offset_minutes = offset
        db.commit()
    finally:
        db.close()


# ---------- the header ----------


@pytest.mark.parametrize(
    ("raw", "expected"),
    [
        (None, None),
        ("", None),
        ("120", 120),
        (" -300 ", -300),
        ("0", 0),
        ("-840", -840),
        ("840", 840),
        ("841", None),
        ("-841", None),
        ("1.5", None),
        ("UTC+2", None),
    ],
)
def test_header_values(raw, expected):
    assert client_utc_offset(raw) == expected


def test_limits_are_the_shared_constants():
    assert _client_clock.MIN_UTC_OFFSET_MINUTES == -840
    assert _client_clock.MAX_UTC_OFFSET_MINUTES == 840


def test_a_film_completed_with_the_header_stores_it_on_its_event(client, alice):
    _, headers = alice
    item = _film(client, _with_clock(headers, "120"))
    events = client.get(f"/media/{item['id']}/rewatch-events", headers=headers).json()
    assert events[0]["utc_offset_minutes"] == 120


def test_without_the_header_the_watch_has_no_offset(client, alice):
    _, headers = alice
    item = _film(client, headers)
    events = client.get(f"/media/{item['id']}/rewatch-events", headers=headers).json()
    assert events[0]["utc_offset_minutes"] is None


def test_an_invalid_header_still_records_the_watch(client, alice):
    _, headers = alice
    item = _film(client, _with_clock(headers, "not a number"))
    events = client.get(f"/media/{item['id']}/rewatch-events", headers=headers).json()
    assert len(events) == 1
    assert events[0]["utc_offset_minutes"] is None


def test_episode_marks_store_the_header_on_every_row(client, alice):
    _, headers = alice
    show = _show(client, headers)
    client.put(f"/media/{show['id']}/episodes/1/1", json={"watched": True}, headers=_with_clock(headers, "-300"))
    episodes, events = _watch_rows(show["id"])
    assert [w.utc_offset_minutes for w in episodes] == [-300]
    assert [e.utc_offset_minutes for e in events] == [-300]


def test_bulk_marks_store_the_header_on_every_row(client, alice):
    _, headers = alice
    show = _show(client, headers, total_episodes=3)
    r = client.post(
        f"/media/{show['id']}/episodes/bulk",
        json={"season": 1, "episodes": [1, 2], "watched": True},
        headers=_with_clock(headers, "60"),
    )
    assert r.status_code == 200, r.text
    episodes, events = _watch_rows(show["id"])
    assert {w.utc_offset_minutes for w in episodes} == {60}
    assert {e.utc_offset_minutes for e in events} == {60}


def test_completing_a_show_stores_the_header_on_the_backfilled_rows(client, alice):
    _, headers = alice
    show = _show(client, headers, total_episodes=2)
    db = SessionLocal()
    try:
        title_id = db.get(LibraryEntry, show["id"]).title_id
        db.add_all(Episode(title_id=title_id, season=1, episode_number=n, air_date=date(2020, 1, n)) for n in (1, 2))
        db.commit()
    finally:
        db.close()
    client.patch(f"/media/{show['id']}", json={"status": "completed"}, headers=_with_clock(headers, "180"))
    episodes, _ = _watch_rows(show["id"])
    assert len(episodes) == 2
    assert {w.utc_offset_minutes for w in episodes} == {180}


def test_a_rewatch_stores_the_header(client, alice):
    _, headers = alice
    show = _show(client, headers, total_episodes=1)
    client.put(f"/media/{show['id']}/episodes/1/1", json={"watched": True}, headers=headers)
    client.post(
        f"/media/{show['id']}/rewatch",
        json={"season": 1, "episode": 1},
        headers=_with_clock(headers, "-120"),
    )
    _, events = _watch_rows(show["id"])
    assert sorted(e.utc_offset_minutes for e in events if e.utc_offset_minutes is not None) == [-120]


def test_creating_a_watching_title_stores_the_header_on_its_first_event(client, alice):
    _, headers = alice
    item = _film(client, _with_clock(headers, "90"), status="watching")
    _, events = _watch_rows(item["id"])
    assert [e.utc_offset_minutes for e in events] == [90]


# ---------- GET /stats ----------


def test_stats_offset_out_of_range_is_422(client, alice):
    _, headers = alice
    assert client.get("/stats?utc_offset=841", headers=headers).status_code == 422
    assert client.get("/stats?utc_offset=-841", headers=headers).status_code == 422
    assert client.get("/stats?utc_offset=840", headers=headers).status_code == 200


def test_a_watch_at_2230_utc_at_plus_two_counts_for_the_next_day(client, alice):
    _, headers = alice
    show = _show(client, headers, total_episodes=1)
    client.put(f"/media/{show['id']}/episodes/1/1", json={"watched": True}, headers=headers)
    when = datetime(2026, 5, 10, 22, 30, tzinfo=UTC)
    _set_clock(show["id"], when, 120)
    local_today = date(2026, 5, 11)
    body = client.get("/stats", params={"utc_offset": 120}, headers=headers).json()
    assert body["activity_by_weekday"] == {"Monday": 1}  # 2026-05-11 is a Monday, local
    assert _streaks([date(2026, 5, 11)], local_today) == (1, 1)


def test_stats_without_offsets_are_unchanged(client, alice):
    _, headers = alice
    show = _show(client, headers, total_episodes=1)
    client.put(f"/media/{show['id']}/episodes/1/1", json={"watched": True}, headers=headers)
    when = datetime(2026, 5, 10, 22, 30, tzinfo=UTC)
    _set_clock(show["id"], when, None)
    body = client.get("/stats", headers=headers).json()
    assert body["activity_by_weekday"] == {"Sunday": 1}


def test_stats_mixed_offsets_use_each_watch_own_day(client, alice):
    _, headers = alice
    show = _show(client, headers, total_episodes=2)
    client.put(f"/media/{show['id']}/episodes/1/1", json={"watched": True}, headers=headers)
    client.put(f"/media/{show['id']}/episodes/1/2", json={"watched": True}, headers=headers)
    db = SessionLocal()
    try:
        first, second = (
            db.query(EpisodeWatch).filter(EpisodeWatch.media_item_id == show["id"]).order_by(EpisodeWatch.id)
        )
        first.watched_at = datetime(2026, 5, 10, 22, 30, tzinfo=UTC)
        first.utc_offset_minutes = 120  # Monday 00:30 local
        second.watched_at = datetime(2026, 5, 10, 12, 0, tzinfo=UTC)
        second.utc_offset_minutes = None  # no offset: the request's (0) applies
        db.commit()
    finally:
        db.close()
    body = client.get("/stats", params={"utc_offset": 0}, headers=headers).json()
    assert body["activity_by_weekday"] == {"Monday": 1, "Sunday": 1}


def test_stats_today_for_the_streak_is_the_callers_today(client, alice):
    _, headers = alice
    show = _show(client, headers, total_episodes=1)
    client.put(f"/media/{show['id']}/episodes/1/1", json={"watched": True}, headers=headers)
    yesterday_utc_late = datetime.now(UTC) - timedelta(days=1)
    _set_clock(show["id"], yesterday_utc_late, None)
    body = client.get("/stats", headers=headers).json()
    assert body["current_streak_days"] == 1
