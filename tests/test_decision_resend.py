#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 03:01:03.532414
Revised: 2026/12/14 04:33:17.063007

Resending a decision's statement: the account is checked before a send is
claimed, and a username statement names the name the decision recorded
(moderation/resend.py, decisions.py)."""

from types import SimpleNamespace

import pytest
from starlette.background import BackgroundTasks

from renar_backend.database import SessionLocal
from renar_backend.models import (
    MailStatus,
    ModerationAction,
    ModerationDecision,
    ModerationDecisionReporter,
    ModerationReason,
    User,
)
from renar_backend.moderation import decisions, resend
from renar_backend.moderation.decisions import Recipient
from renar_backend.refusal import ActionRefused

pytestmark = pytest.mark.regression

DECISION_ID = 7


class _Recording:
    def __init__(self):
        self.calls: list[tuple] = []
        self.kwargs: dict = {}

    def add_task(self, func, *args, **kwargs):
        self.calls.append((func, args))
        self.kwargs = kwargs


class _Db:
    """Just what resend asks a session: the decision, and the account if it still exists."""

    def __init__(self, decision, user):
        self.decision, self.user = decision, user

    def get(self, model, key):
        return self.decision if model is ModerationDecision else self.user

    def commit(self):
        pass


def _decision(**fields) -> ModerationDecision:
    base = {
        "id": DECISION_ID,
        "action": ModerationAction.comment_removed,
        "reason": ModerationReason.spam,
        "user_id": 5,
        "username": "alice",
        "new_username": None,
        "email_status": MailStatus.failed,
    }
    return ModerationDecision(**(base | fields))


def _user(username: str = "alice") -> SimpleNamespace:
    return SimpleNamespace(id=5, email="alice@example.com", language="en", username=username)


@pytest.fixture(autouse=True)
def _no_claim_left_behind():
    yield
    decisions._claims.pop(DECISION_ID, None)


def test_a_missing_account_is_refused_before_a_send_is_claimed():
    """Regression: the claim came first, so a missing account raised AttributeError
    (a 500) and left the decision's send claimed for 15 minutes."""
    with pytest.raises(ActionRefused) as refused:
        resend.resend(_Db(_decision(), None), DECISION_ID, _Recording())
    assert refused.value.status == 409
    assert not decisions.sending(DECISION_ID)


def test_a_username_statement_names_the_name_the_decision_recorded():
    """Regression: every resend named the account's current username, so an old
    reset named whatever the account was called later."""
    decision = _decision(action=ModerationAction.username_reset, new_username="fresh", username="old")
    tasks = _Recording()

    resend.resend(_Db(decision, _user("later")), DECISION_ID, tasks)

    assert tasks.kwargs == {"new_username": "fresh"}
    assert decisions._claims.get(DECISION_ID) is not None  # the send it queued holds its claim


def test_a_username_statement_whose_name_was_never_recorded_is_refused():
    decision = _decision(action=ModerationAction.username_reset, new_username=None)
    with pytest.raises(ActionRefused) as refused:
        resend.resend(_Db(decision, _user()), DECISION_ID, _Recording())
    assert refused.value.status == 409
    assert "wasn't recorded" in refused.value.detail
    assert not decisions.sending(DECISION_ID)


def test_a_username_reset_records_the_new_name_on_its_decision(alice):
    with SessionLocal() as db:
        decisions.record_and_notify(
            db,
            decisions.Measure(
                action=ModerationAction.username_reset,
                reason=ModerationReason.harassment,
                moderator="admin",
                user=db.get(User, alice[0]["id"]),
                new_username="fresh",
                old_username="alice",
            ),
            BackgroundTasks(),
        )
    with SessionLocal() as db:
        row = db.query(ModerationDecision).order_by(ModerationDecision.id.desc()).first()
        assert (row.username, row.new_username) == ("alice", "fresh")
        decisions._claims.pop(row.id, None)


def _run_queued(tasks: BackgroundTasks) -> None:
    for task in tasks.tasks:
        task.func(*task.args, **task.kwargs)


def _reporter_statuses(decision_id: int) -> dict[int, MailStatus]:
    with SessionLocal() as db:
        rows = db.query(ModerationDecisionReporter).filter_by(decision_id=decision_id)
        return {row.reporter_id: row.email_status for row in rows}


def test_resend_reaches_only_the_reporters_not_yet_told(alice, bob, make_user, monkeypatch):
    """Regression: resend passed no reporters, so a reporter whose e-mail failed
    was never retried. Now each reporter has its own status: only the one not
    sent is sent again, and the user's statement, already sent, is not."""
    carol, _ = make_user("carol")
    failing: set[str] = {bob[0]["email"]}
    sent_to: list[str] = []

    def deliver(address, subject, html, *, text):
        sent_to.append(address)
        return MailStatus.failed if address in failing else MailStatus.sent

    monkeypatch.setattr(decisions.mailer, "deliver", deliver)
    with SessionLocal() as db:
        measure = decisions.Measure(
            action=ModerationAction.comment_removed,
            reason=ModerationReason.spam,
            moderator="admin",
            user=db.get(User, alice[0]["id"]),
            reporters=(Recipient.of(db.get(User, bob[0]["id"])), Recipient.of(db.get(User, carol["id"]))),
        )
        first = BackgroundTasks()
        decision_id = decisions.record_and_notify(db, measure, first).id
    _run_queued(first)
    assert _reporter_statuses(decision_id) == {bob[0]["id"]: MailStatus.failed, carol["id"]: MailStatus.sent}
    sent_to.clear()
    failing.clear()

    again = BackgroundTasks()
    with SessionLocal() as db:
        resend.resend(db, decision_id, again)
    _run_queued(again)

    assert sent_to == [bob[0]["email"]]
    assert _reporter_statuses(decision_id) == {bob[0]["id"]: MailStatus.sent, carol["id"]: MailStatus.sent}
    with SessionLocal() as db, pytest.raises(ActionRefused) as refused:
        resend.resend(db, decision_id, BackgroundTasks())
    assert refused.value.status == 409
    decisions._claims.pop(decision_id, None)
