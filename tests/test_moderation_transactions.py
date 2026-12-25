#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 04:33:23.571427
Revised: 2026/12/25 13:04:34.239922


A moderation measure is one transaction: its decision and the measure commit
together, its e-mails are queued only after that commit, a double submit is
refused rather than recorded twice, and a failure leaves nothing behind
(moderation/decisions.py, account_measures.py)."""

import pytest
from starlette.background import BackgroundTasks

from renar_backend.database import SessionLocal
from renar_backend.models import ModerationDecision, User, UserReport
from renar_backend.moderation import account_measures, decisions
from renar_backend.moderation.reasons import Ruling
from renar_backend.refusal import ActionRefused
from renar_backend.users import admin_devices

pytestmark = pytest.mark.regression


@pytest.fixture(autouse=True)
def _no_claims_from_other_tests():
    """Claims are process-local and keyed by decision id, which a fresh test
    database starts again: a send left queued by one test must not hold the id."""
    decisions._claims.clear()
    yield
    decisions._claims.clear()


SPAM = Ruling(moderator="admin", reason="spam")


def _decisions_for(user_id: int) -> int:
    with SessionLocal() as db:
        return db.query(ModerationDecision).filter(ModerationDecision.user_id == user_id).count()


def _is_banned(user_id: int) -> bool:
    with SessionLocal() as db:
        return db.get(User, user_id).banned


def _report_on(user_id: int, reporter_id: int) -> None:
    with SessionLocal() as db:
        db.add(UserReport(reported_user_id=user_id, reporter_id=reporter_id, reason="spam"))
        db.commit()


class _Recording:
    """Records each queued e-mail, and whether the decision was already committed
    (visible from another session) at the moment it was queued."""

    def __init__(self) -> None:
        self.committed_when_queued: list[bool] = []

    def add_task(self, func, *args, **kwargs):
        decision_id = args[0]
        with SessionLocal() as db:
            self.committed_when_queued.append(db.get(ModerationDecision, decision_id) is not None)


def test_a_ban_is_queued_only_after_its_decision_is_committed(alice):
    recording = _Recording()
    with SessionLocal() as db:
        account_measures.ban(db, db.get(User, alice[0]["id"]), SPAM, background_tasks=recording)

    assert recording.committed_when_queued == [True]


def test_a_decision_whose_send_is_already_claimed_is_recorded_but_not_queued_again(alice, caplog):
    first_decision_id = 1  # every test starts from an empty schema
    assert decisions.claim_send(first_decision_id)
    recording = _Recording()
    with SessionLocal() as db:
        account_measures.ban(db, db.get(User, alice[0]["id"]), SPAM, background_tasks=recording)

    assert _decisions_for(alice[0]["id"]) == 1
    assert recording.committed_when_queued == []
    assert f"moderation decision id={first_decision_id} was already being sent: not queued again" in caplog.text


def test_a_double_submit_of_a_ban_is_refused_and_records_one_decision(alice):
    user_id = alice[0]["id"]
    with SessionLocal() as db:
        account_measures.ban(db, db.get(User, user_id), SPAM, background_tasks=BackgroundTasks())
    with SessionLocal() as db, pytest.raises(ActionRefused) as refused:
        account_measures.ban(db, db.get(User, user_id), SPAM, background_tasks=BackgroundTasks())

    assert refused.value.status == 409
    assert _decisions_for(user_id) == 1


def test_a_failure_after_the_decision_leaves_no_decision_no_ban_and_no_e_mail(alice, bob, monkeypatch):
    """Regression: the decision committed first and was e-mailed, so a failure
    after it left a sent statement with no ban behind it."""
    user_id = alice[0]["id"]
    _report_on(user_id, bob[0]["id"])
    monkeypatch.setattr(admin_devices, "forget_all", _boom)
    tasks = BackgroundTasks()

    with SessionLocal() as db, pytest.raises(RuntimeError, match="boom"):
        account_measures.ban(db, db.get(User, user_id), SPAM, background_tasks=tasks)

    assert _decisions_for(user_id) == 0
    assert _is_banned(user_id) is False
    assert tasks.tasks == []
    with SessionLocal() as db:
        assert db.query(UserReport).filter_by(reported_user_id=user_id).count() == 1


def _boom(*args, **kwargs):
    raise RuntimeError("boom")
