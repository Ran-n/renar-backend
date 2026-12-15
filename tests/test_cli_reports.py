#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 02:46:45.274158
Revised: 2026/12/10 02:46:45.274158

The server's commands on reported content (report_cli.py) on the real
Postgres test schema: each records the decision its admin panel button
records, with ``shell`` as the moderator, its e-mails are sent before the
command returns, and each refusal is one stderr line and exit 1.
"""

from datetime import timedelta

import pytest
from _cli_helpers import fake_mail, refusal

from renar_backend import moderation_cli, report_cli
from renar_backend.database import SessionLocal
from renar_backend.models import (
    Comment,
    CommentReport,
    MailStatus,
    ModerationAction,
    ModerationDecision,
    ModerationReason,
    Review,
    ReviewReport,
    ReviewWhitelist,
    UserReport,
    utcnow,
)
from renar_backend.moderation import decisions

FILM = {"media_type": "film", "tmdb_id": 949}


@pytest.fixture
def mails(monkeypatch):
    return fake_mail(monkeypatch)


def _decisions() -> list[ModerationDecision]:
    with SessionLocal() as db:
        return db.query(ModerationDecision).order_by(ModerationDecision.id).all()


def _count(model) -> int:
    with SessionLocal() as db:
        return db.query(model).count()


def _comment(client, headers) -> int:
    r = client.post("/comments", json={"media_type": "film", "title": "Heat", "text": "rude words"}, headers=headers)
    assert r.status_code == 201, r.text
    return r.json()["id"]


def _review(client, alice) -> int:
    with SessionLocal() as db:
        db.add(ReviewWhitelist(user_id=alice[0]["id"]))
        db.commit()
    r = client.post(
        "/media/reviews",
        params={**FILM, "title": "Heat"},
        json={"text": "A genuine masterpiece.", "rating": 95},
        headers=alice[1],
    )
    assert r.status_code == 201, r.text
    return r.json()["id"]


def test_profile_dismiss_of_an_unknown_username_is_refused(capsys):
    assert report_cli.profile_dismiss_main(["nobody"]) == 1
    assert refusal(capsys, "profile-dismiss") == "no account is called 'nobody'"


# ---------- comments ----------


def test_comment_delete_removes_it_and_mails_the_author(client, alice, bob, mails, capsys):
    comment_id = _comment(client, alice[1])
    client.post(f"/comments/{comment_id}/report", headers=bob[1])
    assert report_cli.comment_delete_main([str(comment_id), "--reason", "harassment"]) == 0
    assert f"author id {alice[0]['id']}" in capsys.readouterr().out
    assert _count(Comment) == 0
    [d] = _decisions()
    assert (d.action, d.moderator, d.reporters_notified) == (ModerationAction.comment_removed, "shell", 1)


def test_comment_dismiss_keeps_it_and_tells_the_reporters(client, alice, bob, mails):
    comment_id = _comment(client, alice[1])
    client.post(f"/comments/{comment_id}/report", headers=bob[1])
    assert report_cli.comment_dismiss_main([str(comment_id), "--details", "fair criticism"]) == 0
    assert (_count(Comment), _count(CommentReport)) == (1, 0)
    [d] = _decisions()
    assert (d.action, d.reason, d.note) == (
        ModerationAction.comment_report_dismissed,
        ModerationReason.no_breach,
        "fair criticism",
    )
    assert mails == [("bob@example.com", mails[0][1])]


def test_comment_dismiss_without_reports_is_refused(client, alice, capsys):
    comment_id = _comment(client, alice[1])
    assert report_cli.comment_dismiss_main([str(comment_id)]) == 1
    assert refusal(capsys, "comment-dismiss") == "This comment has no reports"


# ---------- reviews and profiles ----------


def test_review_delete_removes_it(client, alice, mails):
    review_id = _review(client, alice)
    assert report_cli.review_delete_main([str(review_id), "--reason", "spam"]) == 0
    assert _count(Review) == 0
    assert _decisions()[0].action is ModerationAction.review_removed


def test_review_dismiss_clears_its_reports(client, alice, bob, mails):
    review_id = _review(client, alice)
    client.post(f"/media/reviews/{review_id}/report", headers=bob[1])
    assert report_cli.review_dismiss_main([str(review_id)]) == 0
    assert (_count(Review), _count(ReviewReport)) == (1, 0)
    assert _decisions()[0].action is ModerationAction.review_report_dismissed


def test_review_dismiss_without_reports_is_refused(client, alice, capsys):
    review_id = _review(client, alice)
    assert report_cli.review_dismiss_main([str(review_id)]) == 1
    assert refusal(capsys, "review-dismiss") == "This review has no reports"


def test_profile_dismiss_clears_the_reports(client, alice, bob, mails, capsys):
    client.post(f"/users/{alice[0]['id']}/report", json={"reason": "rude name"}, headers=bob[1])
    assert report_cli.profile_dismiss_main(["alice"]) == 0
    assert "Dismissed 1 report(s) on the profile of 'alice'" in capsys.readouterr().out
    assert _count(UserReport) == 0
    assert _decisions()[0].action is ModerationAction.profile_report_dismissed


def test_profile_dismiss_without_reports_is_refused(alice, capsys):
    assert report_cli.profile_dismiss_main(["alice"]) == 1
    assert refusal(capsys, "profile-dismiss") == "This user has no reports"


@pytest.mark.parametrize(
    ("main", "prog", "extra", "kind"),
    [
        (report_cli.comment_delete_main, "comment-delete", ["--reason", "spam"], "comment"),
        (report_cli.comment_dismiss_main, "comment-dismiss", [], "comment"),
        (report_cli.review_delete_main, "review-delete", ["--reason", "spam"], "review"),
        (report_cli.review_dismiss_main, "review-dismiss", [], "review"),
    ],
)
def test_an_unknown_id_is_refused(capsys, main, prog, extra, kind):
    assert main(["999", *extra]) == 1
    assert refusal(capsys, prog) == f"no {kind} has id 999"


# ---------- decision-resend ----------


def _failed_decision(alice, monkeypatch, *, status=MailStatus.failed, age=timedelta(0)) -> int:
    monkeypatch.setattr(decisions.mailer, "deliver", lambda *a, **kw: status)
    assert moderation_cli.ban_main(["alice", "--reason", "spam"]) == 0
    with SessionLocal() as db:
        d = db.query(ModerationDecision).one()
        d.created_at = utcnow() - age
        d.email_status = status
        db.commit()
        return d.id


def test_resend_sends_a_failed_statement_again(alice, monkeypatch, capsys):
    decision_id = _failed_decision(alice, monkeypatch)
    fake_mail(monkeypatch)
    assert report_cli.decision_resend_main([str(decision_id)]) == 0
    assert capsys.readouterr().out.strip().endswith("again: sent.")
    assert _decisions()[0].email_status is MailStatus.sent


def test_resend_waits_while_the_server_may_be_sending(alice, monkeypatch, capsys):
    decision_id = _failed_decision(alice, monkeypatch, status=MailStatus.pending)
    assert report_cli.decision_resend_main([str(decision_id)]) == 1
    assert refusal(capsys, "decision-resend") == "the server may still be sending it; try again in 15 minutes"


def test_resend_takes_a_statement_lost_long_ago(alice, monkeypatch):
    decision_id = _failed_decision(alice, monkeypatch, status=MailStatus.pending, age=timedelta(hours=1))
    fake_mail(monkeypatch)
    assert report_cli.decision_resend_main([str(decision_id)]) == 0
    assert _decisions()[0].email_status is MailStatus.sent


@pytest.mark.parametrize(
    ("decision", "reason"),
    [("sent", "This statement can't be sent again"), ("999", "Decision not found")],
)
def test_resend_refusals(alice, monkeypatch, capsys, decision, reason):
    sent_id = _failed_decision(alice, monkeypatch, status=MailStatus.sent)
    assert report_cli.decision_resend_main([str(sent_id) if decision == "sent" else decision]) == 1
    assert refusal(capsys, "decision-resend") == reason
