#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 11:22:01.937725
Revised: 2026/12/07 15:39:17.518414

Property-based tests (hypothesis) for the watch history items:
- 58: for any sequence of statuses, the stored history is that sequence without
  consecutive repeats;
- 59: a watch's local day is at most one day from its UTC day, and offset 0 is UTC;
- 60: after any sequence of marks, unmarks, grades and date edits, an entry's
  last_watched_at is its newest watch.

The seeded loops beside the feature tests (test_status_history.py, test_watch_dates.py)
stay as fixed regression cases; these explore the input space and shrink a failure.
"""

import uuid
from datetime import UTC, datetime, timedelta

import pytest
from hypothesis import HealthCheck, given, settings
from hypothesis import strategies as st

from renar_backend.constants import MAX_UTC_OFFSET_MINUTES
from renar_backend.database import SessionLocal
from renar_backend.models import EpisodeWatch, LibraryEntry, MediaType, StatusChange, Title, User, WatchStatus
from renar_backend.routers.stats import _local

pytestmark = pytest.mark.property

_db_settings = settings(max_examples=25, deadline=None, suppress_health_check=[HealthCheck.function_scoped_fixture])
_moments = st.datetimes(min_value=datetime(1900, 1, 2), max_value=datetime(2100, 1, 1), timezones=st.just(UTC))
_offsets = st.integers(min_value=-MAX_UTC_OFFSET_MINUTES, max_value=MAX_UTC_OFFSET_MINUTES)


@given(_moments, _offsets, _offsets)
def test_a_local_day_is_at_most_one_day_from_the_utc_day(moment, offset, fallback):
    local = _local(moment, offset, fallback)
    assert abs((local.date() - moment.date()).days) <= 1
    assert local == moment  # the same instant, only the wall clock moves


@given(_moments, _offsets)
def test_offset_zero_is_the_utc_clock_and_a_missing_one_takes_the_fallback(moment, fallback):
    assert _local(moment, 0, fallback).replace(tzinfo=None) == moment.replace(tzinfo=None)
    assert _local(moment, None, fallback) == _local(moment, fallback, 0)
    assert _local(moment, None, fallback).utcoffset() == timedelta(minutes=fallback)


def _entry(db) -> LibraryEntry:
    token = uuid.uuid4().hex[:10]
    user = User(username=f"prop_{token}", email=f"prop_{token}@example.com", password_hash="x")
    title = Title(media_type=MediaType.film, title=f"Prop {token}", title_key=f"prop-{token}")
    db.add_all([user, title])
    db.flush()
    entry = LibraryEntry(user_id=user.id, title_id=title.id, status=WatchStatus.want_to_watch)
    db.add(entry)
    db.flush()
    return entry


def _without_repeats(statuses: list[WatchStatus]) -> list[WatchStatus]:
    kept: list[WatchStatus] = []
    for status in statuses:
        if not kept or kept[-1] != status:
            kept.append(status)
    return kept


@_db_settings
@given(st.lists(st.sampled_from(list(WatchStatus)), max_size=12))
def test_the_history_is_the_status_sequence_without_consecutive_repeats(client, statuses):
    with SessionLocal() as db:
        entry = _entry(db)
        for status in statuses:
            entry.status = status
            db.flush()
        stored = db.query(StatusChange.status).filter(StatusChange.media_item_id == entry.id).order_by(StatusChange.id)
        assert [status for (status,) in stored] == _without_repeats([WatchStatus.want_to_watch, *statuses])
        db.rollback()


_steps = st.lists(
    st.tuples(
        st.sampled_from(["mark", "unmark", "grade", "date"]),
        st.integers(min_value=1, max_value=3),
        st.integers(min_value=1, max_value=3000),
    ),
    max_size=10,
)


def _apply(client, headers, item_id: int, *, step: tuple[str, int, int]) -> None:
    action, episode, days_ago = step
    url = f"/media/{item_id}/episodes/1/{episode}"
    if action == "mark":
        client.put(url, json={"watched": True}, headers=headers)
    elif action == "unmark":
        client.put(url, json={"watched": False}, headers=headers)
    elif action == "grade":
        client.put(url, json={"watched": True, "rating": 50}, headers=headers)
    else:
        when = (datetime.now(UTC) - timedelta(days=days_ago)).isoformat()
        body = {"season": 1, "episode": episode, "watched_at": when}
        client.patch(f"/media/{item_id}/watch-date", json=body, headers=headers)


@_db_settings
@given(_steps)
def test_last_watched_is_the_newest_watch_after_any_sequence(client, alice, steps):
    _, headers = alice
    show = client.post(
        "/media", json={"media_type": "tv_show", "title": "Prop Show", "total_episodes": 3}, headers=headers
    ).json()
    for step in steps:
        _apply(client, headers, show["id"], step=step)
    with SessionLocal() as db:
        watches = [w for (w,) in db.query(EpisodeWatch.watched_at).filter(EpisodeWatch.media_item_id == show["id"])]
        stamp = db.get(LibraryEntry, show["id"]).last_watched_at
    if watches:
        assert stamp == max(watches)
    client.delete(f"/media/{show['id']}", headers=headers)
