#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 10:46:49.418067
Revised: 2026/12/24 20:21:42.399125

Item 63, races: concurrent marks and a runtime change on the same show, each in its own
session and transaction, must leave the trigger-kept total equal to the recomputed one."""

import threading

import pytest
from _correction_helpers import assert_agrees, make_entry, make_show, make_user, make_watches
from _waits import PATIENCE_S

from renar_backend.database import SessionLocal
from renar_backend.models import Episode, LibraryEntry, User

pytestmark = pytest.mark.regression

EPISODES = 6


def _setup() -> tuple[int, int]:
    db = SessionLocal()
    try:
        user = make_user(db)
        title = make_show(db, "Race", 40, episodes=[None] * EPISODES)
        make_entry(db, user, title)
        db.commit()
        return user.id, title.id
    finally:
        db.close()


def _mark(user_id: int, title_id: int, episode: int, *, errors: list) -> None:
    db = SessionLocal()
    try:
        item = db.query(LibraryEntry).filter(LibraryEntry.user_id == user_id, LibraryEntry.title_id == title_id).one()
        make_watches(db, item, episode)
        db.commit()
    except Exception as exc:  # surfaced to the test, never swallowed
        db.rollback()
        errors.append(exc)
    finally:
        db.close()


def _retime(title_id: int, minutes: int, errors: list) -> None:
    db = SessionLocal()
    try:
        episode = db.query(Episode).filter(Episode.title_id == title_id, Episode.episode_number == 1).one()
        episode.runtime_minutes = minutes
        db.commit()
    except Exception as exc:
        db.rollback()
        errors.append(exc)
    finally:
        db.close()


def test_concurrent_marks_and_a_runtime_change_leave_the_total_right():
    user_id, title_id = _setup()
    errors: list = []
    workers = [
        threading.Thread(target=_mark, args=(user_id, title_id, n), kwargs={"errors": errors})
        for n in range(1, EPISODES + 1)
    ]
    workers.append(threading.Thread(target=_retime, args=(title_id, 75, errors)))
    for worker in workers:
        worker.start()
    for worker in workers:
        worker.join(timeout=PATIENCE_S)
    assert all(not worker.is_alive() for worker in workers), "a worker is stuck"
    assert errors == []
    db = SessionLocal()
    try:
        user = db.get(User, user_id)
        assert_agrees(db, user)
    finally:
        db.rollback()
        db.close()
