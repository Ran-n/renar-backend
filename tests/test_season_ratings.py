#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/14 00:22:44.159221
Revised: 2026/12/10 20:23:07.859384

Season completeness: a season is complete once every aired episode of it is watched.
"""

import time

import pytest
from _season_helpers import (
    PAST,
    _catalog,
    _EpisodeRef,
    _episodes,
    _rate,
    _SeasonRef,
    _show,
    _unwatch,
    _watch,
    make_show,
)
from hypothesis import given, settings
from hypothesis import strategies as st

from renar_backend.catalog.progress import completed_seasons, season_is_complete
from renar_backend.database import SessionLocal
from renar_backend.models import Episode, LibraryEntry

pytestmark = pytest.mark.regression


@pytest.fixture
def show(client, alice):
    return make_show(client, alice)


# ---------- completeness ----------


def test_season_completed_flag_only_on_the_write_that_finishes_it(client, show):
    """`season_completed` is true exactly once: on the episode write that
    takes the season from unfinished to finished."""
    item, headers = show
    assert _watch(client, headers, _EpisodeRef(item["id"], 1, 1))["season_completed"] is False
    assert _watch(client, headers, _EpisodeRef(item["id"], 1, 2))["season_completed"] is True
    # re-marking (e.g. to rate the episode) an already complete season: no cue
    assert _watch(client, headers, _EpisodeRef(item["id"], 1, 2), rating=80)["season_completed"] is False
    # unwatching never completes anything
    assert _unwatch(client, headers, _EpisodeRef(item["id"], 1, 2))["season_completed"] is False
    assert _watch(client, headers, _EpisodeRef(item["id"], 1, 2))["season_completed"] is True


def test_bulk_mark_reports_season_completed(client, show):
    item, headers = show
    r = client.post(
        f"/media/{item['id']}/episodes/bulk", json={"season": 1, "episodes": [1], "watched": True}, headers=headers
    )
    assert r.json()["season_completed"] is False
    r = client.post(
        f"/media/{item['id']}/episodes/bulk", json={"season": 1, "episodes": [1, 2], "watched": True}, headers=headers
    )
    assert r.status_code == 200, r.text
    assert r.json()["season_completed"] is True
    r = client.post(
        f"/media/{item['id']}/episodes/bulk", json={"season": 1, "episodes": [1, 2], "watched": False}, headers=headers
    )
    assert r.json()["season_completed"] is False


def test_unaired_episode_does_not_hold_a_season_back(client, show):
    """Season 2 has one aired and one future episode: caught up counts as
    complete, and it is listed as rateable."""
    item, headers = show
    assert _watch(client, headers, _EpisodeRef(item["id"], 2, 1))["season_completed"] is True
    assert _episodes(client, headers, item["id"])["completed_seasons"] == [2]


def test_season_unknown_to_the_catalog_is_never_complete(client, alice):
    """No catalog rows means no way to know the season is finished."""
    _, headers = alice
    item = _show(client, headers, title="Home video")
    assert _watch(client, headers, _EpisodeRef(item["id"], 1, 1))["season_completed"] is False
    assert _episodes(client, headers, item["id"])["completed_seasons"] == []
    assert _rate(client, headers, _SeasonRef(item["id"], 1), rating=80).status_code == 409


def test_undated_episodes_alone_do_not_make_a_season(client, alice):
    _, headers = alice
    item = _show(client, headers)
    _catalog(item["id"], (1, 1, None))
    _watch(client, headers, _EpisodeRef(item["id"], 1, 1))
    assert _episodes(client, headers, item["id"])["completed_seasons"] == []


def test_completed_seasons_lists_every_finished_season_in_order(client, show):
    item, headers = show
    for season, episode in ((2, 1), (1, 1), (1, 2)):
        _watch(client, headers, _EpisodeRef(item["id"], season, episode))
    assert _episodes(client, headers, item["id"])["completed_seasons"] == [1, 2]
    db = SessionLocal()
    try:
        entry = db.get(LibraryEntry, item["id"])
        assert completed_seasons(db, entry) == [1, 2]
        assert season_is_complete(db, entry, 1) is True
        assert season_is_complete(db, entry, 3) is False
    finally:
        db.close()


@pytest.mark.property
# deadline=None: each example writes to a real Postgres schema, and the first one can take
# several times the 200 ms default on a loaded machine (seen in a four-worker coverage run).
@settings(deadline=None)
@given(
    aired=st.sets(st.integers(min_value=1, max_value=8), max_size=8),
    watched=st.sets(st.integers(min_value=1, max_value=8), max_size=8),
)
def test_complete_iff_every_aired_episode_is_watched(aired, watched):
    """The rule itself, on the sets: complete exactly when at least one
    episode aired and none of the aired ones is unwatched."""
    from renar_backend.models import EpisodeWatch, MediaType, Title, User

    db = SessionLocal()
    try:
        title = Title(media_type=MediaType.tv_show, title="Prop")
        user = User(username=f"p{time.monotonic_ns()}", email=f"p{time.monotonic_ns()}@example.com", password_hash="x")
        db.add_all([title, user])
        db.flush()
        entry = LibraryEntry(user_id=user.id, title_id=title.id)
        db.add(entry)
        db.flush()
        db.add_all(Episode(title_id=title.id, season=1, episode_number=n, air_date=PAST) for n in aired)
        db.add_all(EpisodeWatch(media_item_id=entry.id, season=1, episode=n) for n in watched)
        db.flush()
        assert season_is_complete(db, entry, 1) is (bool(aired) and aired <= watched)
    finally:
        db.rollback()
        db.close()
