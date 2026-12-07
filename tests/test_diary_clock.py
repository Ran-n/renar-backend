#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 08:58:18.824221
Revised: 2026/12/07 15:39:15.645008

GET /diary groups each watch by the local day of its own offset (item 59):
a trip's watches stay on their local days, across a page boundary too.
"""

from datetime import UTC, datetime, timedelta

import pytest

from renar_backend.database import SessionLocal
from renar_backend.models import EpisodeWatch

pytestmark = pytest.mark.regression


def _show_with_watches(client, headers, offsets: list[int | None], *, whens: list[datetime]) -> int:
    r = client.post(
        "/media",
        json={"media_type": "tv_show", "title": "Trip", "total_episodes": len(offsets)},
        headers=headers,
    )
    assert r.status_code == 201, r.text
    item_id = r.json()["id"]
    for episode in range(1, len(offsets) + 1):
        client.put(f"/media/{item_id}/episodes/1/{episode}", json={"watched": True}, headers=headers)
    db = SessionLocal()
    try:
        rows = (
            db.query(EpisodeWatch)
            .filter(EpisodeWatch.media_item_id == item_id)
            .order_by(EpisodeWatch.season, EpisodeWatch.episode)
            .all()
        )
        for row, offset, when in zip(rows, offsets, whens, strict=True):
            row.utc_offset_minutes = offset
            row.watched_at = when
        db.commit()
    finally:
        db.close()
    return item_id


def test_a_trip_stays_grouped_by_each_watch_local_day(client, alice):
    _, headers = alice
    # Local times: 2026-05-11 00:30 (+120), 2026-05-11 15:00 (+120),
    # 2026-05-10 23:00 (-300) and 2026-05-10 21:00 (-300), newest first.
    whens = [
        datetime(2026, 5, 10, 22, 30, tzinfo=UTC),
        datetime(2026, 5, 11, 13, 0, tzinfo=UTC),
        datetime(2026, 5, 11, 4, 0, tzinfo=UTC),
        datetime(2026, 5, 11, 2, 0, tzinfo=UTC),
    ]
    _show_with_watches(client, headers, [120, 120, -300, -300], whens=whens)
    rows = client.get("/diary", headers=headers).json()
    assert [row["utc_offset_minutes"] for row in rows] == [120, 120, -300, -300]
    assert [row["episode"] for row in rows] == [2, 1, 3, 4]
    local = [datetime.fromisoformat(row["watched_at"]) + timedelta(minutes=row["utc_offset_minutes"]) for row in rows]
    assert local == sorted(local, reverse=True)


def test_a_page_boundary_does_not_split_a_local_day(client, alice):
    _, headers = alice
    whens = [
        datetime(2026, 5, 11, 13, 0, tzinfo=UTC),
        datetime(2026, 5, 11, 4, 0, tzinfo=UTC),
        datetime(2026, 5, 11, 2, 0, tzinfo=UTC),
    ]
    _show_with_watches(client, headers, [120, -300, -300], whens=whens)
    first = client.get("/diary", params={"page_size": 1}, headers=headers).json()
    second = client.get("/diary", params={"page_size": 1, "page": 2}, headers=headers).json()
    third = client.get("/diary", params={"page_size": 1, "page": 3}, headers=headers).json()
    walked = first + second + third
    assert len(walked) == 3
    assert {row["episode"] for row in walked} == {1, 2, 3}


def test_a_range_is_cut_by_each_watch_own_offset(client, alice):
    _, headers = alice
    # 22:30 UTC on 2026-05-10 is 00:30 on 2026-05-11 at +120: it belongs to the 11th.
    whens = [datetime(2026, 5, 10, 22, 30, tzinfo=UTC)]
    _show_with_watches(client, headers, [120], whens=whens)
    on_the_10th = client.get("/diary", params={"from": "2026-05-10", "to": "2026-05-10"}, headers=headers).json()
    on_the_11th = client.get("/diary", params={"from": "2026-05-11", "to": "2026-05-11"}, headers=headers).json()
    assert on_the_10th == []
    assert len(on_the_11th) == 1


def test_a_watch_without_an_offset_uses_the_request_offset(client, alice):
    _, headers = alice
    whens = [datetime(2026, 5, 10, 22, 30, tzinfo=UTC)]
    _show_with_watches(client, headers, [None], whens=whens)
    as_utc = client.get("/diary", params={"from": "2026-05-10", "to": "2026-05-10"}, headers=headers).json()
    at_plus_two = client.get(
        "/diary", params={"from": "2026-05-11", "to": "2026-05-11", "utc_offset": 120}, headers=headers
    ).json()
    assert len(as_utc) == 1
    assert len(at_plus_two) == 1
    assert at_plus_two[0]["utc_offset_minutes"] is None
