#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 11:22:02.038749
Revised: 2026/12/01 11:22:08.579353

Watch history where it shows (items 58, 59 and 60): a title merge keeps the surviving
entry's status history; a film's diary day follows the clock of its newest watch; an
edited date moves the show on Home and in the stats; two date edits at once both finish
and leave one consistent answer.
"""

from concurrent.futures import ThreadPoolExecutor
from datetime import UTC, datetime, timedelta

import pytest

from renar_backend.catalog.titles import merge_titles
from renar_backend.database import SessionLocal
from renar_backend.models import LibraryEntry, MediaType, StatusChange, Title, WatchStatus

pytestmark = pytest.mark.regression


def _statuses(db, item_id: int) -> list[WatchStatus]:
    rows = db.query(StatusChange.status).filter(StatusChange.media_item_id == item_id).order_by(StatusChange.id)
    return [status for (status,) in rows]


def test_a_title_merge_keeps_the_surviving_entrys_history_and_moves_a_solo_one(client, alice, bob):
    alice_user, _ = alice
    bob_user, _ = bob
    db = SessionLocal()
    try:
        winner = Title(media_type=MediaType.film, tmdb_id=949, title="Heat")
        loser = Title(media_type=MediaType.film, title="Heat (raw)", title_key="heat-raw")
        db.add_all([winner, loser])
        db.flush()
        kept = LibraryEntry(user_id=alice_user["id"], title_id=winner.id, status=WatchStatus.watching)
        dropped = LibraryEntry(user_id=alice_user["id"], title_id=loser.id, status=WatchStatus.want_to_watch)
        solo = LibraryEntry(user_id=bob_user["id"], title_id=loser.id, status=WatchStatus.watching)
        db.add_all([kept, dropped, solo])
        db.flush()
        kept.status = WatchStatus.completed
        solo.status = WatchStatus.dropped
        db.flush()
        dropped_id = dropped.id

        merge_titles(db, loser=loser, winner=winner)
        db.flush()

        assert _statuses(db, kept.id) == [WatchStatus.watching, WatchStatus.completed]
        assert _statuses(db, solo.id) == [WatchStatus.watching, WatchStatus.dropped]
        assert _statuses(db, dropped_id) == []
    finally:
        db.rollback()
        db.close()


def test_a_films_diary_day_follows_the_clock_of_its_newest_watch(client, alice):
    _, headers = alice
    film = client.post("/media", json={"media_type": "film", "title": "Late Film"}, headers=headers).json()
    late_utc = datetime(2025, 5, 5, 22, 30, tzinfo=UTC)
    r = client.patch(
        f"/media/{film['id']}",
        json={"status": "completed"},
        headers={**headers, "X-UTC-Offset": "120"},
    )
    assert r.status_code == 200, r.text
    body = {"watched_at": late_utc.isoformat(), "utc_offset_minutes": 120}
    assert client.patch(f"/media/{film['id']}/watch-date", json=body, headers=headers).status_code == 200
    day = {"from": "2025-05-06", "to": "2025-05-06", "type": "film"}
    rows = client.get("/diary", params=day, headers=headers).json()
    assert [(row["item_id"], row["utc_offset_minutes"]) for row in rows] == [(film["id"], 120)]
    assert client.get("/diary", params={**day, "from": "2025-05-05", "to": "2025-05-05"}, headers=headers).json() == []


def _watched_show(client, headers, title: str) -> int:
    show = client.post(
        "/media", json={"media_type": "tv_show", "title": title, "total_episodes": 5}, headers=headers
    ).json()
    assert client.put(f"/media/{show['id']}/episodes/1/1", json={"watched": True}, headers=headers).status_code == 200
    return show["id"]


def _home(client, headers) -> list[int]:
    params = {"status_filter": "watching", "order_by": "last_watched"}
    return [row["id"] for row in client.get("/media", params=params, headers=headers).json()]


def test_an_edited_date_moves_the_show_on_home_and_in_the_stats(client, alice):
    _, headers = alice
    older = _watched_show(client, headers, "Older")
    newer = _watched_show(client, headers, "Newer")
    assert _home(client, headers)[:2] == [newer, older]
    long_ago = (datetime.now(UTC) - timedelta(days=400)).isoformat()
    body = {"season": 1, "episode": 1, "watched_at": long_ago}
    assert client.patch(f"/media/{newer}/watch-date", json=body, headers=headers).status_code == 200
    assert _home(client, headers)[:2] == [older, newer]
    stats = client.get("/stats", headers=headers).json()
    assert stats["episodes_last_7_days"] == 1  # only Older's watch is still this week
    assert stats["episodes_watched"] == 2


def test_two_date_edits_at_once_both_finish_and_the_stamp_is_the_newest_watch(client, alice):
    _, headers = alice
    show_id = _watched_show(client, headers, "Raced Dates")
    when = [(datetime.now(UTC) - timedelta(days=days)).isoformat() for days in (10, 20)]

    def edit(moment: str) -> int:
        body = {"season": 1, "episode": 1, "watched_at": moment}
        return client.patch(f"/media/{show_id}/watch-date", json=body, headers=headers).status_code

    with ThreadPoolExecutor(max_workers=2) as pool:
        codes = list(pool.map(edit, when))
    assert codes == [200, 200]
    with SessionLocal() as db:
        entry = db.get(LibraryEntry, show_id)
        assert entry.last_watched_at.isoformat() in {
            datetime.fromisoformat(moment).astimezone(entry.last_watched_at.tzinfo).isoformat() for moment in when
        }
    watched = client.get(f"/media/{show_id}/episodes", headers=headers).json()["watched"]
    assert datetime.fromisoformat(watched[0]["watched_at"]) == entry.last_watched_at
