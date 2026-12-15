#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 02:46:45.246941
Revised: 2026/12/13 21:52:05.566395

The server's account measure commands (moderation_cli.py) on the real
Postgres test schema: each records the decision its admin panel button
records, with ``shell`` as the moderator, its e-mails are sent before the
command returns, and each refusal is one stderr line and exit 1. The
commands on reported content are in test_cli_reports.py.
"""

import pytest
from _cli_helpers import fake_mail, refusal, user

from renar_backend import moderation_cli
from renar_backend.database import SessionLocal
from renar_backend.models import (
    AdminRole,
    MailStatus,
    ModerationAction,
    ModerationDecision,
    ReviewWhitelist,
    UserReport,
)
from renar_backend.users import admin_accounts


@pytest.fixture
def mails(monkeypatch):
    return fake_mail(monkeypatch)


def _decisions() -> list[ModerationDecision]:
    with SessionLocal() as db:
        return db.query(ModerationDecision).order_by(ModerationDecision.id).all()


def _count(model) -> int:
    with SessionLocal() as db:
        return db.query(model).count()


# ---------- account measures ----------


def test_ban_suspends_clears_profile_reports_and_mails(client, alice, bob, mails, capsys):
    client.post(f"/users/{alice[0]['id']}/report", json={"reason": "spam bot"}, headers=bob[1])
    assert moderation_cli.ban_main(["alice", "--reason", "spam", "--details", "bulk posts"]) == 0
    assert "Banned 'alice'" in capsys.readouterr().out
    assert (user("alice").banned, user("alice").ban_reason) == (True, "banned by admin=shell")
    [d] = _decisions()
    assert (d.action, d.moderator, d.email_status) == (ModerationAction.account_suspended, "shell", MailStatus.sent)
    assert d.reporters_notified == 1 and _count(UserReport) == 0
    assert {to for to, _ in mails} == {"alice@example.com", "bob@example.com"}


def test_unban_lifts_and_ends_the_measure(alice, mails):
    assert moderation_cli.ban_main(["alice", "--reason", "spam"]) == 0
    assert moderation_cli.unban_main(["alice"]) == 0
    assert user("alice").banned is False
    assert _decisions()[0].measure_ended_at is not None


def test_review_rights_withdrawn_and_given_back(alice, mails):
    assert moderation_cli.review_whitelist_main(["alice"]) == 0
    assert _count(ReviewWhitelist) == 1
    assert moderation_cli.review_unwhitelist_main(["alice", "--reason", "spam"]) == 0
    assert _count(ReviewWhitelist) == 0
    assert _decisions()[0].action is ModerationAction.review_rights_withdrawn
    assert moderation_cli.review_whitelist_main(["alice"]) == 0
    assert _decisions()[0].measure_ended_at is not None


def test_review_rights_withdrawn_as_routine_records_nothing(alice):
    assert moderation_cli.review_whitelist_main(["alice"]) == 0
    assert moderation_cli.review_unwhitelist_main(["alice"]) == 0
    assert (_count(ReviewWhitelist), _count(ModerationDecision)) == (0, 0)


@pytest.mark.parametrize(
    ("main", "prog", "extra"),
    [
        (moderation_cli.ban_main, "user-ban", ["--reason", "spam"]),
        (moderation_cli.unban_main, "user-unban", []),
        (moderation_cli.review_whitelist_main, "user-review-whitelist", []),
        (moderation_cli.review_unwhitelist_main, "user-review-unwhitelist", []),
    ],
)
def test_an_unknown_username_is_refused(capsys, main, prog, extra):
    assert main(["nobody", *extra]) == 1
    assert refusal(capsys, prog) == "no account is called 'nobody'"


def test_a_measure_needs_a_breach_reason():
    with pytest.raises(SystemExit) as exc:
        moderation_cli.ban_main(["alice", "--reason", "no_breach"])
    assert exc.value.code == 2


def _grant_admin(username: str) -> None:
    with SessionLocal() as db:
        admin_accounts.grant(db, username, AdminRole.admin)


def test_the_last_admin_who_can_sign_in_cannot_be_banned(alice, bob, mails, capsys):
    _grant_admin("alice")
    assert moderation_cli.ban_main(["alice", "--reason", "spam"]) == 1
    assert "last admin account" in refusal(capsys, "user-ban")
    _grant_admin("bob")
    assert moderation_cli.ban_main(["bob", "--reason", "spam"]) == 0
    capsys.readouterr()
    assert moderation_cli.ban_main(["alice", "--reason", "spam"]) == 1  # bob is banned: he can't sign in
    assert "last admin account" in refusal(capsys, "user-ban")
    assert user("alice").banned is False and _decisions()[0].moderator == "shell" and len(_decisions()) == 1
