#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/25 09:29:07.830724
Revised: 2026/12/15 15:38:28.226802

Admin actions that finish the job and leave a clean trail: an unban that
forgets the strikes, a rename that is refused whole or recorded whole, a
rate-limit reset for either identifier, lists that survive a deletion while
they load, and logs without codes or typed identifiers.
"""

import logging
from datetime import timedelta

import pytest
from _race_helpers import commit_elsewhere, hide_selects

from renar_backend.config import settings
from renar_backend.database import RequestSessionLocal, SessionLocal
from renar_backend.models import (
    AdminAccount,
    BannedIP,
    InviteCode,
    MailStatus,
    ModerationDecision,
    Review,
    Strike,
    User,
    UserReport,
    WatchEvent,
    utcnow,
)
from renar_backend.moderation import decisions
from renar_backend.routers.admin.users import _user_activity
from renar_backend.users import account_edit, security


def _user(user_id: int) -> User:
    with SessionLocal() as db:
        return db.get(User, user_id)


def _edit(client, admin, user_id, **data):
    return client.post(f"/admin/users/{user_id}/edit", data=data, headers=admin, follow_redirects=False)


# ---------- lists that change while they load ----------


def test_reports_lists_skip_what_was_deleted_meanwhile(client, admin_enabled, alice, bob):
    with SessionLocal() as db:
        db.add(UserReport(reported_user_id=alice[0]["id"], reporter_id=bob[0]["id"], reason="x"))
        db.commit()
    remove = hide_selects(RequestSessionLocal, User, times=1, unless=AdminAccount)
    try:
        r = client.get("/admin/reported-users", headers=admin_enabled)
    finally:
        remove()
    assert r.status_code == 200 and "No reported users" in r.text


def test_reported_reviews_skip_what_was_deleted_meanwhile(client, admin_enabled, alice, bob):
    from test_moderation_decisions import _review

    review = _review(client, *alice)
    client.post(f"/media/reviews/{review['id']}/report", headers=bob[1])
    remove = hide_selects(RequestSessionLocal, Review, times=1)
    try:
        r = client.get("/admin/reported-reviews", headers=admin_enabled)
    finally:
        remove()
    assert r.status_code == 200 and "No reported reviews" in r.text


# ---------- actions that finish the job ----------


def test_unbanning_an_ip_forgets_its_strikes(client, admin_enabled):
    commit_elsewhere(
        BannedIP(ip="203.0.113.7", reason="5 repeated offenses"),
        Strike(ip="203.0.113.7", count=5, reason="flood", last_offense_at=utcnow()),
    )
    with SessionLocal() as db:
        ban_id = db.query(BannedIP).one().id

    assert client.post(f"/admin/bans/{ban_id}/delete", headers=admin_enabled, follow_redirects=False).status_code == 303

    with SessionLocal() as db:
        assert db.query(Strike).count() == 0
    count, until = security.strike_and_maybe_ban("203.0.113.7", "one more")
    assert (count, until is None) == (1, False)  # a first offense again, not a new permanent ban


def test_unbanning_a_ban_that_is_gone_says_so(client, admin_enabled):
    """Lifted in another tab meanwhile: nothing to lift, and nothing else changes."""
    commit_elsewhere(Strike(ip="203.0.113.7", count=2, reason="flood", last_offense_at=utcnow()))
    r = client.post("/admin/bans/999999/delete", headers=admin_enabled, follow_redirects=False)
    assert r.status_code == 404
    with SessionLocal() as db:
        assert db.query(Strike).count() == 1


def test_rate_limit_reset_covers_signing_in_by_email(client, admin_enabled, alice, monkeypatch):
    user, _ = alice
    monkeypatch.setattr(settings, "abuse_guard_enabled", True)
    for _ in range(5):
        security.check_password_attempt_allowed("alice@example.com", "198.51.100.4")
    with pytest.raises(Exception, match="429"):
        security.check_password_attempt_allowed("alice@example.com", "198.51.100.4")

    client.post(f"/admin/users/{user['id']}/reset-login-limit", headers=admin_enabled)

    security.check_password_attempt_allowed("alice@example.com", "198.51.100.4")


@pytest.mark.parametrize(
    "data",
    [
        {"username": "ab"},
        {"username": "   "},
        {"username": "x" * 51},
        {"username": "a\0bc"},
        {"username": "a@bc"},
        {"username": "bоb"},
        {"username": "bob​by"},
    ],
)
def test_bad_usernames_are_refused(client, admin_enabled, alice, data):
    assert _edit(client, admin_enabled, alice[0]["id"], **data).status_code == 422
    assert _user(alice[0]["id"]).username == "alice"


@pytest.mark.parametrize("name", ["BOB", " bob ", "b0b"])
def test_the_panel_refuses_another_accounts_name_in_any_spelling(client, admin_enabled, alice, bob, name):
    assert _edit(client, admin_enabled, alice[0]["id"], username=name).status_code == 409
    assert _user(alice[0]["id"]).username == "alice"


def test_the_panel_trims_a_new_name_and_may_fix_its_case(client, admin_enabled, alice):
    assert _edit(client, admin_enabled, alice[0]["id"], username="  Alice  ").status_code == 303
    assert (_user(alice[0]["id"]).username, _user(alice[0]["id"]).username_key) == ("Alice", "alice")


def test_a_refused_edit_records_no_decision(client, admin_enabled, alice):
    r = _edit(client, admin_enabled, alice[0]["id"], username="renamed", email="nope", reason="harassment")
    assert r.status_code == 422
    with SessionLocal() as db:
        assert db.query(ModerationDecision).count() == 0
    assert _user(alice[0]["id"]).username == "alice"


def test_facts_for_the_user_are_bounded_on_the_server_not_only_in_the_browser(
    client, admin_enabled, alice, monkeypatch
):
    """Regression: the facts became the decision's stored note and e-mail with no server-side bound."""
    monkeypatch.setattr(decisions.mailer, "deliver", lambda *a, **kw: MailStatus.sent)
    uid = alice[0]["id"]
    too_long = _edit(client, admin_enabled, uid, username="renamed", reason="harassment", details="x" * 1001)
    assert too_long.status_code == 422
    with SessionLocal() as db:
        assert db.query(ModerationDecision).count() == 0
    at_the_limit = _edit(client, admin_enabled, uid, username="renamed", reason="harassment", details="x" * 1000)
    assert at_the_limit.status_code == 303
    with SessionLocal() as db:
        assert len(db.query(ModerationDecision).one().note) == 1000


def test_losing_the_race_for_a_username_is_a_409_without_a_decision(client, admin_enabled, alice, bob, monkeypatch):
    monkeypatch.setattr(account_edit, "clean_username", lambda *a: "bob")  # bob's name looked free
    r = _edit(client, admin_enabled, alice[0]["id"], username="bob", reason="harassment")
    assert r.status_code == 409
    with SessionLocal() as db:
        assert db.query(ModerationDecision).count() == 0


def test_same_username_and_email_is_no_change(client, admin_enabled, alice):
    r = _edit(client, admin_enabled, alice[0]["id"], username="alice", email="alice@example.com", reason="spam")
    assert r.status_code == 303
    with SessionLocal() as db:
        assert db.query(ModerationDecision).count() == 0


def test_rename_decision_keeps_the_name_it_changed(client, admin_enabled, alice, monkeypatch):
    monkeypatch.setattr(decisions.mailer, "deliver", lambda *a, **kw: MailStatus.sent)
    assert _edit(client, admin_enabled, alice[0]["id"], username="renamed", reason="harassment").status_code == 303
    with SessionLocal() as db:
        d = db.query(ModerationDecision).one()
        assert (d.username, d.content_excerpt) == ("alice", "alice")


def test_user_page_counts_everything_but_charts_only_the_last_days(client, admin_enabled, alice):
    user, headers = alice
    item = client.post("/media", json={"media_type": "film", "title": "Heat"}, headers=headers).json()["id"]
    with SessionLocal() as db:
        db.add(WatchEvent(media_item_id=item, watched_at=utcnow() - timedelta(days=400)))
        db.commit()

        activity = _user_activity(db, user["id"])
    assert activity.library_items == 1 and len(activity.add_ts) == 1
    assert activity.watch_ts == []


# ---------- logs ----------


def test_invite_codes_and_typed_usernames_stay_out_of_the_logs(client, admin_enabled, caplog):
    with caplog.at_level(logging.DEBUG, logger="renar_backend"):
        client.post("/admin/invites/create", headers=admin_enabled, follow_redirects=False)
        with SessionLocal() as db:
            invite = db.query(InviteCode).one()
            code, code_id = invite.code, invite.id
        for action in ("revoke", "restore", "restore-expiry", "reset-uses", "delete"):
            client.post(f"/admin/invites/{code_id}/{action}", headers=admin_enabled)
        client.post("/admin/login", data={"username": "hunter2-typed-here", "password": "x", "code": "000000"})

    assert f"revoked invite id={code_id}" in caplog.text
    assert code not in caplog.text
    assert "hunter2-typed-here" not in caplog.text
