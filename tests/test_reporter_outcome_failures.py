#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 18:54:00.000000
Revised: 2026/12/14 18:54:00.000000

Telling the reporters of a decision (moderation/decisions.py _send_reporters):
a reporter whose account is gone is skipped, and a failure telling one
reporter is logged and the others are still told; the failed one stays due.
"""

import logging

import pytest
from sqlalchemy.orm.attributes import set_committed_value
from test_moderation_decisions import _comment, _decisions, _post
from test_moderation_decisions import carol as _carol_fixture
from test_moderation_decisions import sent as _sent_fixture

from renar_backend.database import SessionLocal
from renar_backend.models import MailStatus, ModerationDecision
from renar_backend.moderation import decisions

sent = _sent_fixture  # the shared fake mail server
carol = _carol_fixture  # the third reporter

pytestmark = pytest.mark.regression


def _dismissed_reports(client, admin_enabled, author_headers, *, reporters) -> int:
    """A comment by the author, reported by ``reporters`` (their headers), whose
    reports were dismissed. Returns the decision id."""
    comment = _comment(client, author_headers, "fine words")
    for headers in reporters:
        client.post(f"/comments/{comment['id']}/report", headers=headers)
    r = _post(client, admin_enabled, f"/comments/{comment['id']}/dismiss-reports", reason="no_breach")
    assert r.status_code == 303
    [decision] = _decisions()
    return decision.id


def test_a_reporter_whose_account_is_gone_is_skipped_and_the_rest_are_told(
    client,
    admin_enabled,
    alice,
    bob,
    carol,
    sent,
    caplog,
):
    sent["status"] = MailStatus.failed  # the outcome e-mails fail, so both rows are due
    decision_id = _dismissed_reports(client, admin_enabled, alice[1], reporters=(bob[1], carol[1]))
    sent.update(status=MailStatus.sent, mails=[])
    with SessionLocal() as db:
        decision = db.get(ModerationDecision, decision_id)
        gone, kept = sorted(decision.reporters, key=lambda row: row.reporter_id)
        gone_id, kept_id = gone.reporter_id, kept.reporter_id
        set_committed_value(gone, "reporter", None)  # as if deleted after the rows were loaded
        with caplog.at_level(logging.INFO, logger=decisions.__name__):
            decisions._send_reporters(db, decision)

    assert [mail[0] for mail in sent["mails"]] == ["carol@example.com"]
    assert "account is gone" in caplog.text
    with SessionLocal() as db:
        statuses = {row.reporter_id: row.email_status for row in db.get(ModerationDecision, decision_id).reporters}
    assert statuses == {gone_id: MailStatus.failed, kept_id: MailStatus.sent}


def test_a_failure_telling_one_reporter_is_logged_and_the_others_are_still_told(
    client,
    admin_enabled,
    alice,
    bob,
    carol,
    sent,
    caplog,
    monkeypatch,
):
    sent["status"] = MailStatus.failed
    decision_id = _dismissed_reports(client, admin_enabled, alice[1], reporters=(bob[1], carol[1]))
    sent.update(status=MailStatus.sent, mails=[])
    original = decisions._notify_reporter

    def flaky(decision, reporter):
        if reporter.username == "bob":
            raise RuntimeError("statement broke")
        return original(decision, reporter)

    monkeypatch.setattr(decisions, "_notify_reporter", flaky)
    with SessionLocal() as db:
        decisions._send_reporters(db, db.get(ModerationDecision, decision_id))

    assert [mail[0] for mail in sent["mails"]] == ["carol@example.com"]
    assert any(r.levelno == logging.ERROR and "telling one reporter failed" in r.getMessage() for r in caplog.records)
    with SessionLocal() as db:
        statuses = [row.email_status for row in db.get(ModerationDecision, decision_id).reporters]
    assert sorted(statuses, key=lambda status: status is MailStatus.sent) == [MailStatus.failed, MailStatus.sent]
