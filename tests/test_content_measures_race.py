#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 03:01:03.016507
Revised: 2026/12/24 20:21:41.537369

A report filed while a moderation action runs. The target is locked first
(decisions.lock_row), so the report waits for the action's commit: a report on
a dismissed target is one filed after the reporters were told, so it stays
open unanswered for the next decision, and a report on a removed target finds
it gone (its insert fails on the foreign key), never a silent loss.
"""

import threading
import time

import pytest
from _catalog_helpers import seed_title
from _race_helpers import commit_elsewhere
from _waits import PATIENCE_S
from sqlalchemy.exc import IntegrityError
from starlette.background import BackgroundTasks

from renar_backend.database import SessionLocal
from renar_backend.models import Comment, CommentReport, MediaType, User, UserReport
from renar_backend.moderation import account_measures, content_measures
from renar_backend.moderation.reasons import Ruling

pytestmark = pytest.mark.regression

NO_BREACH = Ruling(moderator="admin", reason="no_breach")
SPAM = Ruling(moderator="admin", reason="spam")
_WAIT_BEFORE_SNAPSHOT = 0.5  # long enough for the report to reach the lock


class _ReportInFlight:
    """A report from another session, started from inside the action at the
    point where it has taken its lock: it can only wait for the action's commit."""

    def __init__(self, make_report) -> None:
        self._make = make_report
        self._thread: threading.Thread | None = None
        self.error: IntegrityError | None = None

    def start(self) -> None:
        self._thread = threading.Thread(target=self._run)
        self._thread.start()
        time.sleep(_WAIT_BEFORE_SNAPSHOT)

    def _run(self) -> None:
        try:
            self._make()
        except IntegrityError as exc:
            self.error = exc

    def finish(self) -> None:
        assert self._thread is not None
        self._thread.join(timeout=PATIENCE_S)
        assert not self._thread.is_alive()


def _start_once_on_first_call(monkeypatch, module, snapshot_name: str, *, flight: _ReportInFlight) -> None:
    """Start the in-flight report the first time the action takes its reporter snapshot."""
    real = getattr(module, snapshot_name)
    started: list[bool] = []

    def snapshot(db, target_id):
        if not started:
            started.append(True)
            flight.start()
        return real(db, target_id)

    monkeypatch.setattr(module, snapshot_name, snapshot)


def _comment(alice_id: int, bob_id: int) -> int:
    with SessionLocal() as db:
        comment = Comment(user_id=alice_id, title_id=seed_title(db, MediaType.tv_show, title="Dark"), text="x")
        db.add(comment)
        db.flush()
        db.add(CommentReport(comment_id=comment.id, user_id=bob_id))
        db.commit()
        return comment.id


def test_a_comment_report_waiting_on_a_dismissal_stays_open(alice, bob, make_user, monkeypatch):
    late, _ = make_user("carol")
    comment_id = _comment(alice[0]["id"], bob[0]["id"])
    flight = _ReportInFlight(lambda: _report_comment(comment_id, late["id"]))
    _start_once_on_first_call(monkeypatch, content_measures, "comment_reporters", flight=flight)

    with SessionLocal() as db:
        told = content_measures.dismiss_comment_reports(
            db, db.get(Comment, comment_id), NO_BREACH, background_tasks=BackgroundTasks()
        )
    flight.finish()

    assert told == 1  # only bob was in the snapshot, taken under the lock
    assert flight.error is None
    with SessionLocal() as db:
        assert {r.user_id for r in db.query(CommentReport).filter_by(comment_id=comment_id)} == {late["id"]}


def test_a_comment_report_waiting_on_a_removal_finds_the_comment_gone(alice, bob, make_user, monkeypatch):
    late, _ = make_user("carol")
    comment_id = _comment(alice[0]["id"], bob[0]["id"])
    flight = _ReportInFlight(lambda: _report_comment(comment_id, late["id"]))
    _start_once_on_first_call(monkeypatch, content_measures, "comment_reporters", flight=flight)

    with SessionLocal() as db:
        content_measures.delete_comment(db, db.get(Comment, comment_id), SPAM, background_tasks=BackgroundTasks())
    flight.finish()

    assert flight.error is not None
    assert "foreign key" in str(flight.error.orig).lower()
    with SessionLocal() as db:
        assert db.get(Comment, comment_id) is None
        assert db.query(CommentReport).filter_by(comment_id=comment_id).count() == 0


def _report_comment(comment_id: int, reporter_id: int) -> None:
    commit_elsewhere(CommentReport(comment_id=comment_id, user_id=reporter_id))


def _report_profile(user_id: int, reporter_id: int) -> None:
    commit_elsewhere(UserReport(reported_user_id=user_id, reporter_id=reporter_id, reason="spam"))


def _profile_reported_by(alice_id: int, bob_id: int) -> int:
    with SessionLocal() as db:
        db.add(UserReport(reported_user_id=alice_id, reporter_id=bob_id, reason="spam"))
        db.commit()
    return alice_id


def test_a_profile_report_waiting_on_a_dismissal_stays_open(alice, bob, make_user, monkeypatch):
    late, _ = make_user("carol")
    reported = _profile_reported_by(alice[0]["id"], bob[0]["id"])
    flight = _ReportInFlight(lambda: _report_profile(reported, late["id"]))
    _start_once_on_first_call(monkeypatch, content_measures, "profile_reporters", flight=flight)

    with SessionLocal() as db:
        told = content_measures.dismiss_profile_reports(db, reported, NO_BREACH, background_tasks=BackgroundTasks())
    flight.finish()

    assert told == 1
    with SessionLocal() as db:
        assert {r.reporter_id for r in db.query(UserReport).filter_by(reported_user_id=reported)} == {late["id"]}


def test_a_profile_report_waiting_on_a_ban_stays_open(alice, bob, make_user, monkeypatch):
    late, _ = make_user("carol")
    reported = _profile_reported_by(alice[0]["id"], bob[0]["id"])
    flight = _ReportInFlight(lambda: _report_profile(reported, late["id"]))
    _start_once_on_first_call(monkeypatch, account_measures, "profile_reporters", flight=flight)
    ruling = Ruling(moderator="admin", reason="illegal_content")

    with SessionLocal() as db:
        account_measures.ban(db, db.get(User, reported), ruling, background_tasks=BackgroundTasks())
    flight.finish()

    with SessionLocal() as db:
        assert {r.reporter_id for r in db.query(UserReport).filter_by(reported_user_id=reported)} == {late["id"]}
