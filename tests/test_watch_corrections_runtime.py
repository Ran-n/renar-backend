#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 10:44:26.420478
Revised: 2026/12/01 10:44:26.420478

Item 63, per scenario: watches and runtimes. After each change, the trigger-kept total equals
the from-scratch total (_total_watch_minutes_by_user)."""

import pytest
from _correction_helpers import assert_agrees, make_entry, make_show, make_user, make_watches

from renar_backend.database import SessionLocal
from renar_backend.models import Episode, EpisodeWatch, User, WatchStatus

pytestmark = pytest.mark.regression


def test_marking_and_unmarking_an_episode_counts_its_own_runtime():
    db = SessionLocal()
    try:
        user = make_user(db)
        title = make_show(db, "Mark", 40, [60, None])
        item = make_entry(db, user, title)
        assert_agrees(db, user)
        make_watches(db, item, 1)  # own 60 over the show's 40
        assert_agrees(db, user)
        make_watches(db, item, 2)  # no own runtime: the show's 40 only
        assert_agrees(db, user)
        db.query(EpisodeWatch).filter(EpisodeWatch.media_item_id == item.id, EpisodeWatch.episode == 1).delete()
        db.flush()
        item.episodes_watched = 1
        db.flush()
        assert_agrees(db, user)
        assert db.query(User.total_watch_minutes).filter(User.id == user.id).scalar() == 40
    finally:
        db.rollback()
        db.close()


def test_a_bulk_watch_and_a_completed_show_count_their_own_runtimes():
    db = SessionLocal()
    try:
        user = make_user(db)
        title = make_show(db, "Bulk", 40, [60, 70, None])
        item = make_entry(db, user, title)
        make_watches(db, item, 1, 2, 3)
        assert_agrees(db, user)
        item.status = WatchStatus.completed
        db.flush()
        assert_agrees(db, user)
    finally:
        db.rollback()
        db.close()


def test_a_runtime_added_changed_and_removed_moves_every_watcher():
    db = SessionLocal()
    try:
        first, second = make_user(db), make_user(db)
        title = make_show(db, "Runtime", 40, [None, None])
        a = make_entry(db, first, title)
        b = make_entry(db, second, title)
        make_watches(db, a, 1)
        make_watches(db, b, 1, 2)
        assert_agrees(db, first)
        assert_agrees(db, second)
        episode = db.query(Episode).filter(Episode.title_id == title.id, Episode.episode_number == 1).one()
        episode.runtime_minutes = 55
        db.flush()
        assert_agrees(db, first)
        assert_agrees(db, second)
        episode.runtime_minutes = 25
        db.flush()
        assert_agrees(db, first)
        assert_agrees(db, second)
        episode.runtime_minutes = None
        db.flush()
        assert_agrees(db, first)
        assert_agrees(db, second)
    finally:
        db.rollback()
        db.close()


def test_a_show_runtime_change_with_a_mix_of_own_and_show_runtimes():
    db = SessionLocal()
    try:
        user = make_user(db)
        title = make_show(db, "Mixed", 40, [60, None, 30])
        item = make_entry(db, user, title)
        make_watches(db, item, 1, 2, 3)
        assert_agrees(db, user)
        title.runtime_minutes = 90
        db.flush()
        assert_agrees(db, user)
        title.runtime_minutes = None
        db.flush()
        assert_agrees(db, user)  # the default of 40 applies again
    finally:
        db.rollback()
        db.close()


def test_an_imported_watch_row_is_counted_like_a_marked_one():
    db = SessionLocal()
    try:
        user = make_user(db)
        title = make_show(db, "Import", 40, [65])
        item = make_entry(db, user, title)
        db.add(EpisodeWatch(media_item_id=item.id, season=1, episode=1, date_origin=None))
        db.flush()
        assert_agrees(db, user)
    finally:
        db.rollback()
        db.close()
