#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/15 12:07:07.790559
Revised: 2026/12/15 12:12:39.681042

Moderation actions whose target went away between the page and the action,
and a resend that loses its claim or its commit: each refuses or rolls back
cleanly instead of failing on a missing row or leaving a claim held.
"""

import logging
from types import SimpleNamespace

import pytest
from starlette.background import BackgroundTasks

from renar_backend.database import SessionLocal
from renar_backend.models import MailStatus, ModerationAction, ModerationDecision, ModerationReason, User
from renar_backend.moderation import account_measures, content_measures, decisions, resend
from renar_backend.moderation.reasons import Ruling
from renar_backend.refusal import ActionRefused

SPAM = Ruling(moderator="admin", reason="spam")
GONE = SimpleNamespace(id=2**31 - 1)  # an id no row has: deleted after the page showed it


@pytest.mark.parametrize(
    ("action", "detail"),
    [
        (content_measures.delete_comment, "Comment not found"),
        (content_measures.delete_review, "Review not found"),
        (content_measures.dismiss_review_reports, "This review has no reports"),
        (account_measures.unwhitelist_review, "User not found"),
    ],
)
def test_an_action_on_a_target_already_gone_is_refused_404(client, action, detail):
    with SessionLocal() as db, pytest.raises(ActionRefused) as refused:
        action(db, GONE, SPAM, background_tasks=BackgroundTasks())
    assert (refused.value.status, refused.value.detail) == (404, detail)


def test_sending_the_statements_of_a_decision_already_gone_sends_nothing(client, caplog):
    assert decisions.claim_send(GONE.id)
    with caplog.at_level(logging.WARNING, logger="renar_backend.moderation.decisions"):
        decisions.send_statements(GONE.id, None)
    assert "is gone: nothing to send" in caplog.text
    assert not decisions.sending(GONE.id)  # the claim ended with the send


def _failed_decision(user_id: int, monkeypatch) -> int:
    """A comment removal whose statement to the user failed to send."""
    monkeypatch.setattr(decisions.mailer, "deliver", lambda *args, **kwargs: MailStatus.failed)
    tasks = BackgroundTasks()
    with SessionLocal() as db:
        measure = decisions.Measure(
            action=ModerationAction.comment_removed,
            reason=ModerationReason.spam,
            moderator="admin",
            user=db.get(User, user_id),
        )
        decision_id = decisions.record_and_notify(db, measure, tasks).id
    for task in tasks.tasks:
        task.func(*task.args, **task.kwargs)
    return decision_id


def test_a_resend_that_loses_the_claim_to_another_send_is_refused(alice, monkeypatch):
    decision_id = _failed_decision(alice[0]["id"], monkeypatch)
    monkeypatch.setattr(resend, "claim_send", lambda _decision_id: False)  # another send claimed it just now
    with SessionLocal() as db, pytest.raises(ActionRefused) as refused:
        resend.resend(db, decision_id, BackgroundTasks())
    assert (refused.value.status, refused.value.detail) == (409, resend.CANNOT_RESEND)


def test_a_resend_whose_commit_fails_rolls_back_and_frees_its_claim(alice, monkeypatch):
    decision_id = _failed_decision(alice[0]["id"], monkeypatch)
    tasks = BackgroundTasks()
    with SessionLocal() as db:

        def refused_commit():
            raise RuntimeError("the database went away")

        monkeypatch.setattr(db, "commit", refused_commit)
        with pytest.raises(RuntimeError):
            resend.resend(db, decision_id, tasks)
    assert not decisions.sending(decision_id)
    assert tasks.tasks == []
    with SessionLocal() as db:
        assert db.get(ModerationDecision, decision_id).email_status is MailStatus.failed
