#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 10:44:26.514127
Revised: 2026/12/07 15:39:19.108629

Item 63, per scenario: relinks, merges, deletes and accounts. After each change, the trigger-kept
total equals the from-scratch total (_total_watch_minutes_by_user)."""

import pytest
from _correction_helpers import assert_agrees, make_entry, make_show, make_user, make_watches

from renar_backend.catalog.titles import merge_titles
from renar_backend.database import SessionLocal
from renar_backend.models import EpisodeWatch, LibraryEntry, User
from renar_backend.users import accounts

pytestmark = pytest.mark.regression


def test_relinking_an_entry_to_another_title_moves_its_corrections():
    db = SessionLocal()
    try:
        user = make_user(db)
        old = make_show(db, "Old", 40, episodes=[60])
        new = make_show(db, "New", 25, episodes=[35])
        item = make_entry(db, user, old)
        make_watches(db, item, 1)
        assert_agrees(db, user)
        item.title_id = new.id
        db.flush()
        assert_agrees(db, user)
    finally:
        db.rollback()
        db.close()


def test_a_title_merge_recounts_the_watchers_corrections():
    db = SessionLocal()
    try:
        user = make_user(db)
        winner = make_show(db, "Winner", 40, episodes=[50])
        loser = make_show(db, "Loser", 45, episodes=[70])
        loser.tmdb_id = None
        item = make_entry(db, user, loser)
        make_watches(db, item, 1)
        assert_agrees(db, user)
        merge_titles(db, loser=loser, winner=winner)
        db.flush()
        assert_agrees(db, user)
    finally:
        db.rollback()
        db.close()


def test_deleting_an_entry_takes_its_corrections_off():
    db = SessionLocal()
    try:
        user = make_user(db)
        title = make_show(db, "Gone", 40, episodes=[60, 60])
        item = make_entry(db, user, title)
        make_watches(db, item, 1, 2)
        assert_agrees(db, user)
        db.delete(item)
        db.flush()
        assert_agrees(db, user)
        assert db.query(User.total_watch_minutes).filter(User.id == user.id).scalar() == 0
    finally:
        db.rollback()
        db.close()


def test_deleting_an_account_leaves_no_total_behind():
    db = SessionLocal()
    try:
        user = make_user(db)
        title = make_show(db, "Account", 40, episodes=[60])
        item = make_entry(db, user, title)
        make_watches(db, item, 1)
        db.commit()
        accounts.delete_account(user, db)
        db.commit()
        assert db.query(LibraryEntry).filter(LibraryEntry.user_id == user.id).count() == 0
        assert db.query(EpisodeWatch).filter(EpisodeWatch.media_item_id == item.id).count() == 0
    finally:
        db.rollback()
        db.close()
