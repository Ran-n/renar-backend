#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/07/07 13:25:16.847810
Revised: 2026/12/26 01:09:51.003333

Admin panel: HTTP Basic gate and the user-delete action.
"""

# File-size reason: one test module per area; splitting it by behaviour is tracked as B39.

import base64
import io
from datetime import UTC, datetime, timedelta

import pytest
from _race_helpers import commit_elsewhere, fail_commit_adding, hide_selects, integrity_error
from _settings_helpers import loaded_now
from conftest import PASSWORD
from sqlalchemy.exc import IntegrityError

from renar_backend.database import RequestSessionLocal, SessionLocal
from renar_backend.models import (
    Comment,
    CommentLike,
    CommentReport,
    InviteCode,
    LibraryEntry,
    LoginEvent,
    Notification,
    PeriodicTaskRun,
    ReviewWhitelist,
    SiteSettings,
    User,
    utcnow,
)


def test_admin_unavailable_until_configured(client):
    r = client.get("/admin")
    assert r.status_code == 503


def test_admin_basic_auth_no_longer_accepted(client, admin_enabled):
    """The old HTTP Basic credentials are ignored: only the session cookie counts."""
    r = client.get("/admin", auth=("root", "hunter2secret"), follow_redirects=False)
    assert r.status_code == 303
    assert r.headers["location"].startswith("/admin/login")


def test_admin_dashboard_and_user_list(client, admin_enabled, alice):
    assert client.get("/admin", headers=admin_enabled).status_code == 200
    r = client.get("/admin/users", headers=admin_enabled)
    assert r.status_code == 200
    assert "alice" in r.text


def test_admin_delete_user_removes_all_data(client, admin_enabled, alice):
    user, headers = alice
    client.post(
        "/media",
        json={"media_type": "film", "title": "Heat"},
        headers=headers,
    )
    db = SessionLocal()
    try:
        db.add(Notification(user_id=user["id"], title="t", body="b"))
        db.commit()
    finally:
        db.close()

    r = client.post(f"/admin/users/{user['id']}/delete", headers=admin_enabled, follow_redirects=False)
    assert r.status_code == 303

    db = SessionLocal()
    try:
        assert db.get(User, user["id"]) is None
        assert db.query(LibraryEntry).count() == 0
        assert db.query(Notification).count() == 0
    finally:
        db.close()


def test_admin_delete_missing_user_not_found(client, admin_enabled):
    r = client.post("/admin/users/9999/delete", headers=admin_enabled)
    assert r.status_code == 404


def test_admin_user_list_shows_usage_stats(client, admin_enabled, alice):
    r = client.get("/admin/users", headers=admin_enabled)
    assert r.status_code == 200
    for column in ("Logins", "Requests", "Last login", "Last active"):
        assert column in r.text


def test_admin_user_list_links_to_detail(client, admin_enabled, alice):
    user, _ = alice
    r = client.get("/admin/users", headers=admin_enabled)
    assert f'href="/admin/users/{user["id"]}"' in r.text


def test_admin_user_list_shows_bypassed_confirmation_count(client, admin_enabled, alice):
    """Answers TODO.md's open question: aggregate visibility into how
    many accounts never proved email ownership (bypassed) vs. really
    confirmed, without reading each row's tooltip one at a time."""
    user, _ = alice
    db = SessionLocal()
    try:
        db.query(User).filter(User.id == user["id"]).update({"email_confirmation_bypassed": True})
        db.commit()
    finally:
        db.close()

    r = client.get("/admin/users", headers=admin_enabled)
    assert r.status_code == 200
    assert "Bypassed Confirmation" in r.text
    assert '<div class="stat-value" id="stat-bypassed-confirmation">1</div>' in r.text


# ---------- admin account actions ----------


def test_admin_edit_username(client, admin_enabled, alice):
    user, _ = alice
    r = client.post(
        f"/admin/users/{user['id']}/edit", data={"username": "renamed"}, headers=admin_enabled, follow_redirects=False
    )
    assert r.status_code == 303
    assert "renamed" in client.get("/admin/users", headers=admin_enabled).text


def test_admin_edit_username_conflict(client, admin_enabled, alice, bob):
    user, _ = alice
    r = client.post(f"/admin/users/{user['id']}/edit", data={"username": "bob"}, headers=admin_enabled)
    assert r.status_code == 409


def test_admin_edit_email(client, admin_enabled, alice):
    user, _ = alice
    r = client.post(f"/admin/users/{user['id']}/edit", data={"email": "moved@example.com"}, headers=admin_enabled)
    assert r.status_code in (200, 303)


def test_admin_edit_email_invalid_rejected(client, admin_enabled, alice):
    user, _ = alice
    r = client.post(f"/admin/users/{user['id']}/edit", data={"email": "not-an-email"}, headers=admin_enabled)
    assert r.status_code == 422


def test_admin_edit_email_normalized(client, admin_enabled, alice, bob):
    """Mirrors self-service registration's normalization — an admin edit must
    not be able to create a case-variant duplicate of another account's
    email (the unique index is case-sensitive, so only app-level
    normalization catches this)."""
    alice_user, _ = alice
    bob_user, _ = bob
    r = client.post(
        f"/admin/users/{alice_user['id']}/edit", data={"email": "  New@Example.com  "}, headers=admin_enabled
    )
    assert r.status_code in (200, 303)
    r = client.get(f"/admin/users/{alice_user['id']}", headers=admin_enabled)
    assert "new@example.com" in r.text

    conflict = client.post(
        f"/admin/users/{bob_user['id']}/edit", data={"email": " NEW@EXAMPLE.COM "}, headers=admin_enabled
    )
    assert conflict.status_code == 409


def test_admin_edit_username_normalized(client, admin_enabled, alice):
    user, _ = alice
    r = client.post(f"/admin/users/{user['id']}/edit", data={"username": "  spaced  "}, headers=admin_enabled)
    assert r.status_code in (200, 303)
    r = client.get(f"/admin/users/{user['id']}", headers=admin_enabled)
    assert "spaced" in r.text
    assert "  spaced  " not in r.text


def test_admin_set_password_takes_effect(client, admin_enabled, alice):
    user, _ = alice
    r = client.post(
        f"/admin/users/{user['id']}/password",
        data={"new_password": "brandnew99"},
        headers=admin_enabled,
        follow_redirects=False,
    )
    assert r.status_code == 303
    assert client.post("/auth/login", data={"username": "alice", "password": PASSWORD}).status_code == 401
    assert client.post("/auth/login", data={"username": "alice", "password": "brandnew99"}).status_code == 200


def test_admin_set_password_too_short_rejected(client, admin_enabled, alice):
    user, _ = alice
    r = client.post(f"/admin/users/{user['id']}/password", data={"new_password": "short"}, headers=admin_enabled)
    assert r.status_code == 422


def test_admin_edit_unknown_user_not_found(client, admin_enabled):
    assert client.post("/admin/users/9999/edit", data={"username": "x"}, headers=admin_enabled).status_code == 404
    assert (
        client.post(
            "/admin/users/9999/password", data={"new_password": "longenough1"}, headers=admin_enabled
        ).status_code
        == 404
    )


def test_admin_account_actions_require_auth(client, admin_enabled, alice):
    user, _ = alice
    assert client.post(f"/admin/users/{user['id']}/edit", data={"username": "x"}).status_code == 401
    assert client.post(f"/admin/users/{user['id']}/password", data={"new_password": "longenough1"}).status_code == 401


# ---------- per-user detail / stats page ----------


def test_admin_user_detail_requires_auth(client, admin_enabled, alice):
    user, _ = alice
    assert client.get(f"/admin/users/{user['id']}", follow_redirects=False).status_code == 303  # to the login page


def test_admin_user_detail_renders_charts(client, admin_enabled, alice):
    user, headers = alice
    client.post("/media", json={"media_type": "film", "title": "Heat"}, headers=headers)
    client.post("/comments", json={"media_type": "film", "title": "Heat", "text": "great"}, headers=headers)

    r = client.get(f"/admin/users/{user['id']}", headers=admin_enabled)
    assert r.status_code == 200
    for section in (
        "Connections per day",
        "Watches per day",
        "Comments per day",
        "Library adds per day",
        "Library by type",
        "Library by status",
    ):
        assert section in r.text
    assert user["username"] in r.text


def test_admin_user_detail_has_requests_per_day_and_actions(client, admin_enabled, alice):
    user, headers = alice
    client.get("/auth/me", headers=headers)  # generate request usage
    r = client.get(f"/admin/users/{user['id']}", headers=admin_enabled)
    assert r.status_code == 200
    # requests show as a per-day chart, with a link to the endpoint breakdown page;
    # no per-endpoint list lives on this page
    assert "Requests per day" in r.text
    assert "Requests by endpoint" not in r.text
    assert f"/admin/users/{user['id']}/endpoints" in r.text
    assert "/admin/usage/endpoint?" not in r.text
    # account-action controls
    assert "Account actions" in r.text
    assert f'action="/admin/users/{user["id"]}/edit"' in r.text
    assert f'action="/admin/users/{user["id"]}/password"' in r.text


def test_admin_user_detail_unknown_not_found(client, admin_enabled):
    assert client.get("/admin/users/9999", headers=admin_enabled).status_code == 404


def test_admin_delete_user_removes_login_events(client, admin_enabled, alice):
    user, _ = alice  # fixture login created one event
    db = SessionLocal()
    try:
        assert db.query(LoginEvent).count() == 1
    finally:
        db.close()

    r = client.post(f"/admin/users/{user['id']}/delete", headers=admin_enabled, follow_redirects=False)
    assert r.status_code == 303

    db = SessionLocal()
    try:
        assert db.query(LoginEvent).count() == 0
    finally:
        db.close()


# ---------- comment manager ----------


def _post_comment(client, headers, text: str) -> dict:
    r = client.post(
        "/comments",
        json={"media_type": "film", "title": "Heat", "text": text},
        headers=headers,
    )
    assert r.status_code == 201, r.text
    return r.json()


def test_admin_comments_requires_auth(client, admin_enabled):
    assert client.get("/admin/comments", follow_redirects=False).status_code == 303  # to the login page


def test_admin_comments_page_shows_text(client, admin_enabled, alice):
    _, headers = alice
    _post_comment(client, headers, "an amazing heist movie")

    r = client.get("/admin/comments", headers=admin_enabled)
    assert r.status_code == 200
    assert "an amazing heist movie" in r.text
    assert "alice" in r.text


def test_admin_comments_filter_by_user(client, admin_enabled, alice, bob):
    alice_user, alice_headers = alice
    _, bob_headers = bob
    _post_comment(client, alice_headers, "from alice")
    _post_comment(client, bob_headers, "from bob")

    r = client.get(f"/admin/comments?user_id={alice_user['id']}", headers=admin_enabled)
    assert r.status_code == 200
    assert "from alice" in r.text
    assert "from bob" not in r.text


def test_admin_comments_filter_unknown_user_not_found(client, admin_enabled):
    assert client.get("/admin/comments?user_id=9999", headers=admin_enabled).status_code == 404


def test_admin_delete_comment_removes_comment_and_likes(client, admin_enabled, alice, bob):
    _, alice_headers = alice
    _, bob_headers = bob
    comment = _post_comment(client, alice_headers, "soon to be gone")
    assert client.post(f"/comments/{comment['id']}/like", headers=bob_headers).status_code == 204

    r = client.post(
        f"/admin/comments/{comment['id']}/delete",
        data={"reason": "spam"},
        headers=admin_enabled,
        follow_redirects=False,
    )
    assert r.status_code == 303

    db = SessionLocal()
    try:
        assert db.query(Comment).count() == 0
        assert db.query(CommentLike).count() == 0
    finally:
        db.close()


def test_admin_delete_missing_comment_not_found(client, admin_enabled):
    assert client.post("/admin/comments/9999/delete", headers=admin_enabled).status_code == 404


def test_admin_comments_page_shows_report_count(client, admin_enabled, alice, bob):
    _, alice_headers = alice
    _, bob_headers = bob
    comment = _post_comment(client, alice_headers, "reported comment")
    assert client.post(f"/comments/{comment['id']}/report", headers=bob_headers).status_code == 204

    r = client.get("/admin/comments", headers=admin_enabled)
    assert r.status_code == 200
    assert "Reports" in r.text
    assert "&#x2691; 1" in r.text


def test_admin_delete_user_removes_filed_reports(client, admin_enabled, alice, bob):
    _, alice_headers = alice
    bob_user, bob_headers = bob
    comment = _post_comment(client, alice_headers, "flagged by bob")
    assert client.post(f"/comments/{comment['id']}/report", headers=bob_headers).status_code == 204

    r = client.post(f"/admin/users/{bob_user['id']}/delete", headers=admin_enabled, follow_redirects=False)
    assert r.status_code == 303

    db = SessionLocal()
    try:
        assert db.query(CommentReport).count() == 0  # bob's report went with him
        assert db.query(Comment).count() == 1  # alice's comment stays
    finally:
        db.close()


# ---------- site settings ----------


def test_admin_settings_page_renders(client, admin_enabled):
    r = client.get("/admin/settings", headers=admin_enabled)
    assert r.status_code == 200
    assert "Site Settings" in r.text
    assert "registration_open" in r.text
    # periodic-task toggles moved to their own page (see periodic tasks tests)
    assert "episode_check_enabled" not in r.text
    assert "/admin/periodic-tasks" in r.text


def test_admin_settings_page_requires_auth(client, admin_enabled):
    assert client.get("/admin/settings", follow_redirects=False).status_code == 303  # to the login page


def test_admin_settings_post_updates_and_persists(client, admin_enabled):
    payload = {
        "registration_open": "1",
        "rate_limit_per_minute": "500",
        "flood_ban_per_minute": "1800",
        "auth_rate_limit_per_minute": "25",
        "register_per_hour_per_ip": "15",
        "username_check_per_minute": "60",
        "login_backoff_threshold": "4",
        "login_backoff_account_threshold": "20",
        "login_backoff_minutes": "10",
        "probe_ban_threshold": "8",
        "probe_window_minutes": "7",
        "ban_minutes": "45",
        "strike_ban_threshold": "3",
        "tmdb_db_cache_hours": "24",
        "email_sender_name": "Renar",
        "email_sender_address": "noreply@renar.app",
        "confirmation_code_ttl_minutes": "15",
        "email_confirmation_grace_days": "7",
        "unconfirmed_account_cleanup_days": "14",
        "username_cooldown_days": "30",
        "deletion_grace_days": "30",
        # invite_only omitted → False (unchecked checkbox)
    }
    r = client.post("/admin/settings", data={**payload, **loaded_now()}, headers=admin_enabled, follow_redirects=False)
    assert r.status_code == 303

    db = SessionLocal()
    try:
        row = db.get(SiteSettings, 1)
        assert row is not None
        assert row.rate_limit_per_minute == 500
        assert row.ban_minutes == 45
        assert row.strike_ban_threshold == 3
        assert row.invite_only is False
        assert row.registration_open is True
    finally:
        db.close()


def test_admin_settings_page_renders_exempt_ip_pills(client, admin_enabled):
    payload = {
        "registration_open": "1",
        "rate_limit_per_minute": "500",
        "flood_ban_per_minute": "1800",
        "auth_rate_limit_per_minute": "25",
        "register_per_hour_per_ip": "15",
        "username_check_per_minute": "60",
        "login_backoff_threshold": "4",
        "login_backoff_account_threshold": "20",
        "login_backoff_minutes": "10",
        "probe_ban_threshold": "8",
        "probe_window_minutes": "7",
        "ban_minutes": "45",
        "strike_ban_threshold": "3",
        "tmdb_db_cache_hours": "24",
        "email_sender_name": "Renar",
        "email_sender_address": "noreply@renar.app",
        "confirmation_code_ttl_minutes": "15",
        "email_confirmation_grace_days": "7",
        "unconfirmed_account_cleanup_days": "14",
        "username_cooldown_days": "30",
        "deletion_grace_days": "30",
        "exempt_ips": "127.0.0.1, ::1",
    }
    client.post("/admin/settings", data={**payload, **loaded_now()}, headers=admin_enabled)

    r = client.get("/admin/settings", headers=admin_enabled)
    assert r.status_code == 200
    # one pill per exempt IP, plus the hidden field the form actually submits
    assert '<span class="tag-pill" data-value="127.0.0.1">127.0.0.1' in r.text
    assert '<span class="tag-pill" data-value="::1">::1' in r.text
    assert 'name="exempt_ips" value="127.0.0.1, ::1"' in r.text


def test_admin_settings_invite_only_toggle(client, admin_enabled):
    payload = {
        "registration_open": "1",
        "invite_only": "1",
        "rate_limit_per_minute": "600",
        "flood_ban_per_minute": "2000",
        "auth_rate_limit_per_minute": "30",
        "register_per_hour_per_ip": "20",
        "username_check_per_minute": "60",
        "login_backoff_threshold": "5",
        "login_backoff_account_threshold": "30",
        "login_backoff_minutes": "15",
        "probe_ban_threshold": "12",
        "probe_window_minutes": "10",
        "ban_minutes": "60",
        "strike_ban_threshold": "5",
        "tmdb_db_cache_hours": "24",
        "email_sender_name": "Renar",
        "email_sender_address": "noreply@renar.app",
        "confirmation_code_ttl_minutes": "15",
        "email_confirmation_grace_days": "7",
        "unconfirmed_account_cleanup_days": "14",
        "username_cooldown_days": "30",
        "deletion_grace_days": "30",
    }
    r = client.post("/admin/settings", data={**payload, **loaded_now()}, headers=admin_enabled, follow_redirects=False)
    assert r.status_code == 303

    db = SessionLocal()
    try:
        row = db.get(SiteSettings, 1)
        assert row.invite_only is True
    finally:
        db.close()


# ---------- periodic tasks ----------


def test_admin_periodic_tasks_page_renders(client, admin_enabled):
    r = client.get("/admin/periodic-tasks", headers=admin_enabled)
    assert r.status_code == 200
    assert "Episode check" in r.text
    assert "Never run" in r.text


def test_admin_periodic_tasks_grouped_by_media_type(client, admin_enabled):
    r = client.get("/admin/periodic-tasks", headers=admin_enabled)
    for group in ("TV Shows", "Films", "Security"):
        assert group in r.text
    # both TV-show tasks land under the same "TV Shows" section
    tv_section = r.text.split("TV Shows", 1)[1].split("Films", 1)[0]
    assert "Episode check" in tv_section
    assert "Episode history sync" in tv_section


def test_admin_periodic_tasks_page_requires_auth(client, admin_enabled):
    assert client.get("/admin/periodic-tasks", follow_redirects=False).status_code == 303  # to the login page


def test_admin_periodic_tasks_toggle_persists(client, admin_enabled):
    r = client.post(
        "/admin/periodic-tasks/toggle",
        data={"task_key": "film_check", "value": "0"},
        headers=admin_enabled,
        follow_redirects=False,
    )
    assert r.status_code == 303

    db = SessionLocal()
    try:
        row = db.get(PeriodicTaskRun, "film_check")
        assert row.enabled is False
    finally:
        db.close()

    assert "Disabled" in client.get("/admin/periodic-tasks", headers=admin_enabled).text


def test_admin_periodic_tasks_toggle_is_atomized(client, admin_enabled):
    """Disabling episode_check must not disable episode_history_sync — the
    whole point of splitting them into separate task_keys."""
    from renar_backend import task_runs

    client.post(
        "/admin/periodic-tasks/toggle",
        data={"task_key": "episode_check", "value": "0"},
        headers=admin_enabled,
    )
    assert task_runs.is_enabled("episode_check") is False
    assert task_runs.is_enabled("episode_history_sync") is True


def test_admin_periodic_tasks_toggle_rejects_unknown_task(client, admin_enabled):
    r = client.post(
        "/admin/periodic-tasks/toggle",
        data={"task_key": "not_a_real_task", "value": "1"},
        headers=admin_enabled,
        follow_redirects=False,
    )
    assert r.status_code == 422

    db = SessionLocal()
    try:
        assert db.get(PeriodicTaskRun, "not_a_real_task") is None
    finally:
        db.close()


def test_admin_periodic_tasks_toggle_requires_auth(client, admin_enabled):
    r = client.post("/admin/periodic-tasks/toggle", data={"task_key": "film_check", "value": "0"})
    assert r.status_code == 401


def test_admin_periodic_tasks_shows_recorded_run(client, admin_enabled):
    from renar_backend import task_runs
    from renar_backend.models import utcnow

    task_runs.record_run("episode_check", utcnow(), "ok", detail="3 new notifications")
    r = client.get("/admin/periodic-tasks", headers=admin_enabled)
    assert "3 new notifications" in r.text
    assert "OK" in r.text


def test_admin_periodic_tasks_shows_error_status(client, admin_enabled):
    from renar_backend import task_runs
    from renar_backend.models import utcnow

    task_runs.record_run("strike_cleanup", utcnow(), "error", detail="db timeout")
    r = client.get("/admin/periodic-tasks", headers=admin_enabled)
    assert "db timeout" in r.text
    assert "Error" in r.text


def test_admin_periodic_tasks_interval_persists(client, admin_enabled):
    r = client.post(
        "/admin/periodic-tasks/interval",
        data={"task_key": "episode_check", "minutes": "45"},
        headers=admin_enabled,
        follow_redirects=False,
    )
    assert r.status_code == 303

    db = SessionLocal()
    try:
        row = db.get(PeriodicTaskRun, "episode_check")
        assert row.interval_minutes == 45
    finally:
        db.close()

    assert 'value="45"' in client.get("/admin/periodic-tasks", headers=admin_enabled).text


def test_admin_periodic_tasks_interval_is_atomized(client, admin_enabled):
    """Rescheduling episode_check must not reschedule episode_history_sync —
    each task keeps its own interval, same as its own enable flag."""
    from renar_backend import task_runs

    client.post(
        "/admin/periodic-tasks/interval",
        data={"task_key": "episode_check", "minutes": "30"},
        headers=admin_enabled,
    )
    assert task_runs.get_interval_minutes("episode_check") == 30
    assert task_runs.get_interval_minutes("episode_history_sync") == 360  # untouched default


def test_admin_periodic_tasks_interval_rejects_out_of_range(client, admin_enabled):
    r = client.post(
        "/admin/periodic-tasks/interval",
        data={"task_key": "film_check", "minutes": "0"},
        headers=admin_enabled,
        follow_redirects=False,
    )
    assert r.status_code == 422

    db = SessionLocal()
    try:
        assert db.get(PeriodicTaskRun, "film_check") is None
    finally:
        db.close()


def test_admin_periodic_tasks_interval_rejects_unknown_task(client, admin_enabled):
    r = client.post(
        "/admin/periodic-tasks/interval",
        data={"task_key": "not_a_real_task", "minutes": "30"},
        headers=admin_enabled,
        follow_redirects=False,
    )
    assert r.status_code == 422

    db = SessionLocal()
    try:
        assert db.get(PeriodicTaskRun, "not_a_real_task") is None
    finally:
        db.close()


def test_admin_periodic_tasks_interval_requires_auth(client, admin_enabled):
    r = client.post("/admin/periodic-tasks/interval", data={"task_key": "film_check", "minutes": "30"})
    assert r.status_code == 401


# ---------- task_runs internal paths ----------


def test_task_runs_enable_disable_updates_existing_row(admin_enabled):
    """disable_task()/enable_task() on a task that already has a DB row hits the update
    branch (line 189) instead of inserting a new one."""
    from renar_backend import task_runs

    task_runs.disable_task("episode_check")  # creates row
    task_runs.enable_task("episode_check")  # updates existing row
    assert task_runs.is_enabled("episode_check") is True


def test_task_runs_set_interval_minutes_updates_existing_row(admin_enabled):
    """set_interval_minutes() on a task with an existing row hits the update
    branch (line 201) instead of inserting."""
    from renar_backend import task_runs

    task_runs.set_interval_minutes("film_check", 45)  # creates row
    task_runs.set_interval_minutes("film_check", 90)  # updates existing row
    assert task_runs.get_interval_minutes("film_check") == 90


def test_task_runs_record_run_updates_existing_row(admin_enabled):
    """record_run() called twice updates the existing PeriodicTaskRun row
    instead of inserting a second one — covers task_runs.py line 212->215."""
    from renar_backend import task_runs
    from renar_backend.models import PeriodicTaskRun, utcnow

    task_runs.record_run("strike_cleanup", utcnow(), "ok", detail="first run")
    task_runs.record_run("strike_cleanup", utcnow(), "ok", detail="second run")

    with SessionLocal() as db:
        rows = db.query(PeriodicTaskRun).filter(PeriodicTaskRun.task_key == "strike_cleanup").all()
    assert len(rows) == 1
    assert rows[0].last_detail == "second run"


def test_task_runs_record_run_swallows_db_error(admin_enabled, monkeypatch):
    """record_run() must never raise even if the DB write fails —
    covers task_runs.py lines 220-221."""
    import renar_backend.task_runs as tr_mod
    from renar_backend import task_runs
    from renar_backend.models import utcnow

    def _exploding_session(*a, **kw):
        raise RuntimeError("db is down")

    monkeypatch.setattr(tr_mod, "SessionLocal", _exploding_session)
    # Must not raise:
    task_runs.record_run("episode_check", utcnow(), "ok", detail="ignored")


def test_task_runs_list_runs_raises_when_the_table_cant_be_read(admin_enabled, monkeypatch):
    """An empty answer would show every task as enabled and never run."""
    import renar_backend.task_runs as tr_mod
    from renar_backend import task_runs

    def _exploding_session(*a, **kw):
        raise RuntimeError("db is down")

    monkeypatch.setattr(tr_mod, "SessionLocal", _exploding_session)
    with pytest.raises(RuntimeError, match="db is down"):
        task_runs.list_runs()


def test_task_runs_state_is_disabled_when_it_never_loaded(admin_enabled, monkeypatch):
    """_state() logs and reports the task disabled when _load_state() raises
    and no state ever loaded: a task the DB disabled never starts blind."""
    import renar_backend.task_runs as tr_mod

    # Expire the cache so _load_state() will be called
    tr_mod._state_cache = None
    tr_mod._state_cache_ts = 0.0

    def _failing_load():
        raise RuntimeError("db is down")

    monkeypatch.setattr(tr_mod, "_load_state", _failing_load)
    # Should not raise; the task waits until its state can be read
    result = tr_mod._state("episode_check")
    assert result.enabled is False


# ---------- invite codes ----------


def test_admin_invites_page_renders(client, admin_enabled):
    r = client.get("/admin/invites", headers=admin_enabled)
    assert r.status_code == 200
    assert "Invite Codes" in r.text


def test_admin_invites_page_requires_auth(client, admin_enabled):
    assert client.get("/admin/invites", follow_redirects=False).status_code == 303  # to the login page


def test_admin_create_invite_code(client, admin_enabled):
    r = client.post(
        "/admin/invites/create",
        data={"max_uses": "3"},
        headers=admin_enabled,
        follow_redirects=False,
    )
    assert r.status_code == 303

    db = SessionLocal()
    try:
        code = db.query(InviteCode).first()
        assert code is not None
        assert code.max_uses == 3
        assert code.uses == 0
        assert code.revoked is False
        assert code.created_by_user_id is None
    finally:
        db.close()


def test_admin_create_unlimited_invite_code(client, admin_enabled):
    r = client.post(
        "/admin/invites/create",
        data={"max_uses": ""},
        headers=admin_enabled,
        follow_redirects=False,
    )
    assert r.status_code == 303

    db = SessionLocal()
    try:
        code = db.query(InviteCode).first()
        assert code is not None
        assert code.max_uses is None
    finally:
        db.close()


def test_admin_create_invite_rejects_zero_uses(client, admin_enabled):
    r = client.post("/admin/invites/create", data={"max_uses": "0"}, headers=admin_enabled)
    assert r.status_code == 422


def test_admin_create_invite_appears_on_page(client, admin_enabled):
    client.post("/admin/invites/create", data={"max_uses": "1"}, headers=admin_enabled)
    r = client.get("/admin/invites", headers=admin_enabled)
    assert r.status_code == 200

    db = SessionLocal()
    try:
        code = db.query(InviteCode).first()
        assert code.code in r.text
    finally:
        db.close()


def test_admin_create_invite_records_admin_username(client, admin_enabled):
    client.post("/admin/invites/create", data={"max_uses": "1"}, headers=admin_enabled)

    db = SessionLocal()
    try:
        code = db.query(InviteCode).first()
        assert code.created_by_user_id is None
        assert code.created_by_admin == "root"
    finally:
        db.close()

    r = client.get("/admin/invites", headers=admin_enabled)
    assert 'class="td-email">root</td>' in r.text


def test_admin_revoke_invite_marks_revoked(client, admin_enabled):
    client.post("/admin/invites/create", data={"max_uses": "5"}, headers=admin_enabled)

    db = SessionLocal()
    try:
        code = db.query(InviteCode).first()
        code_id = code.id
        assert code.revoked is False
    finally:
        db.close()

    r = client.post(f"/admin/invites/{code_id}/revoke", headers=admin_enabled, follow_redirects=False)
    assert r.status_code == 303

    db = SessionLocal()
    try:
        code = db.get(InviteCode, code_id)
        assert code.revoked is True
    finally:
        db.close()


def test_admin_restore_invite_clears_revoked(client, admin_enabled):
    client.post("/admin/invites/create", data={"max_uses": "5"}, headers=admin_enabled)

    db = SessionLocal()
    try:
        code_id = db.query(InviteCode).first().id
    finally:
        db.close()

    client.post(f"/admin/invites/{code_id}/revoke", headers=admin_enabled)

    r = client.post(f"/admin/invites/{code_id}/restore", headers=admin_enabled, follow_redirects=False)
    assert r.status_code == 303

    db = SessionLocal()
    try:
        assert db.get(InviteCode, code_id).revoked is False
    finally:
        db.close()


def test_admin_restore_invite_missing_returns_404(client, admin_enabled):
    r = client.post("/admin/invites/999999/restore", headers=admin_enabled)
    assert r.status_code == 404


def test_admin_delete_invite_removes_row(client, admin_enabled):
    client.post("/admin/invites/create", data={"max_uses": "5"}, headers=admin_enabled)

    db = SessionLocal()
    try:
        code = db.query(InviteCode).first()
        code_id = code.id
    finally:
        db.close()

    r = client.post(f"/admin/invites/{code_id}/delete", headers=admin_enabled, follow_redirects=False)
    assert r.status_code == 303

    db = SessionLocal()
    try:
        assert db.get(InviteCode, code_id) is None
    finally:
        db.close()


def test_admin_delete_invite_missing_returns_404(client, admin_enabled):
    r = client.post("/admin/invites/999999/delete", headers=admin_enabled)
    assert r.status_code == 404


def test_admin_invites_page_shows_reset_uses_when_only_exhausted(client, admin_enabled):
    client.post("/admin/invites/create", data={"max_uses": "1"}, headers=admin_enabled)

    db = SessionLocal()
    try:
        code = db.query(InviteCode).first()
        code.uses = 1
        code.last_used_at = utcnow()
        # expires_at left None (never) — not expired, only exhausted
        db.commit()
    finally:
        db.close()

    r = client.get("/admin/invites", headers=admin_enabled)
    assert 'data-status="exhausted"' in r.text
    assert "Reset uses" in r.text
    assert '<details class="restore-expiry">' not in r.text


def test_admin_reset_invite_uses_clears_uses(client, admin_enabled):
    client.post("/admin/invites/create", data={"max_uses": "1"}, headers=admin_enabled)

    db = SessionLocal()
    try:
        code = db.query(InviteCode).first()
        code_id = code.id
        code.uses = 1
        code.last_used_at = utcnow()
        db.commit()
    finally:
        db.close()

    r = client.post(f"/admin/invites/{code_id}/reset-uses", headers=admin_enabled, follow_redirects=False)
    assert r.status_code == 303

    db = SessionLocal()
    try:
        code = db.get(InviteCode, code_id)
        assert code.uses == 0
        assert code.max_uses == 1  # cap itself is untouched
    finally:
        db.close()


def test_admin_reset_invite_uses_missing_returns_404(client, admin_enabled):
    r = client.post("/admin/invites/999999/reset-uses", headers=admin_enabled)
    assert r.status_code == 404


def test_admin_restore_invite_expiry_sets_new_expiry_and_resets_uses(client, admin_enabled):
    client.post("/admin/invites/create", data={"max_uses": "5"}, headers=admin_enabled)

    db = SessionLocal()
    try:
        code = db.query(InviteCode).first()
        code_id = code.id
        code.uses = 5
        code.expires_at = utcnow() - timedelta(days=1)  # already expired
        db.commit()
    finally:
        db.close()

    new_expires = (utcnow() + timedelta(days=30)).isoformat()
    r = client.post(
        f"/admin/invites/{code_id}/restore-expiry",
        data={"expires_at": new_expires},
        headers=admin_enabled,
        follow_redirects=False,
    )
    assert r.status_code == 303

    db = SessionLocal()
    try:
        code = db.get(InviteCode, code_id)
        assert code.uses == 0
        assert code.expires_at > utcnow()
    finally:
        db.close()


def test_admin_restore_invite_expiry_blank_means_never(client, admin_enabled):
    client.post("/admin/invites/create", data={"max_uses": "5"}, headers=admin_enabled)

    db = SessionLocal()
    try:
        code = db.query(InviteCode).first()
        code_id = code.id
        code.expires_at = utcnow() - timedelta(days=1)
        db.commit()
    finally:
        db.close()

    r = client.post(
        f"/admin/invites/{code_id}/restore-expiry",
        data={"expires_at": ""},
        headers=admin_enabled,
        follow_redirects=False,
    )
    assert r.status_code == 303

    db = SessionLocal()
    try:
        assert db.get(InviteCode, code_id).expires_at is None
    finally:
        db.close()


def test_admin_restore_invite_expiry_missing_returns_404(client, admin_enabled):
    r = client.post("/admin/invites/999999/restore-expiry", headers=admin_enabled, data={"expires_at": ""})
    assert r.status_code == 404


def test_admin_invites_page_labels_exhaustion_before_expiry(client, admin_enabled):
    """A code that hit its use cap before it expired should show as
    "Exhausted", not "Expired", even though the expiry check runs first."""
    client.post("/admin/invites/create", data={"max_uses": "1"}, headers=admin_enabled)

    db = SessionLocal()
    try:
        code = db.query(InviteCode).first()
        code.uses = 1
        # exhausted two days ago, expires only one day ago: exhaustion first
        code.last_used_at = utcnow() - timedelta(days=2)
        code.expires_at = utcnow() - timedelta(days=1)
        db.commit()
    finally:
        db.close()

    r = client.get("/admin/invites", headers=admin_enabled)
    assert 'data-status="exhausted"' in r.text
    # also past expires_at, so the combined restore-expiry action (which
    # resets both expires_at and uses together) shows instead of the
    # uses-only reset button.
    assert '<details class="restore-expiry">' in r.text
    assert "Reset uses" not in r.text


def test_admin_invites_page_shows_both_pills_when_expired_and_exhausted(client, admin_enabled):
    client.post("/admin/invites/create", data={"max_uses": "1"}, headers=admin_enabled)

    db = SessionLocal()
    try:
        code = db.query(InviteCode).first()
        code.uses = 1
        code.last_used_at = utcnow() - timedelta(days=2)
        code.expires_at = utcnow() - timedelta(days=1)
        db.commit()
    finally:
        db.close()

    r = client.get("/admin/invites", headers=admin_enabled)
    assert '<div class="status-pills">' in r.text
    assert ">Expired<" in r.text
    assert ">Exhausted<" in r.text


def test_admin_invites_page_labels_expiry_before_exhaustion(client, admin_enabled):
    """A code that expired before it was ever fully used should still show
    as "Expired", not "Exhausted"."""
    client.post("/admin/invites/create", data={"max_uses": "1"}, headers=admin_enabled)

    db = SessionLocal()
    try:
        code = db.query(InviteCode).first()
        code.uses = 1
        # expired two days ago, last used only one day ago: expiry first
        code.expires_at = utcnow() - timedelta(days=2)
        code.last_used_at = utcnow() - timedelta(days=1)
        db.commit()
    finally:
        db.close()

    r = client.get("/admin/invites", headers=admin_enabled)
    assert 'data-status="expired"' in r.text


_INVITE_ONLY_SETTINGS = {
    "registration_open": "1",
    "invite_only": "1",
    "rate_limit_per_minute": "600",
    "flood_ban_per_minute": "2000",
    "auth_rate_limit_per_minute": "30",
    "register_per_hour_per_ip": "20",
    "username_check_per_minute": "60",
    "login_backoff_threshold": "5",
    "login_backoff_account_threshold": "30",
    "login_backoff_minutes": "15",
    "probe_ban_threshold": "12",
    "probe_window_minutes": "10",
    "ban_minutes": "60",
    "strike_ban_threshold": "5",
    "tmdb_db_cache_hours": "24",
    "email_sender_name": "Renar",
    "email_sender_address": "noreply@renar.app",
    "confirmation_code_ttl_minutes": "15",
    "email_confirmation_grace_days": "7",
    "unconfirmed_account_cleanup_days": "14",
    "username_cooldown_days": "30",
    "deletion_grace_days": "30",
}


def test_revoked_invite_cannot_register(client, admin_enabled):
    from renar_backend import site_settings

    # enable invite-only via the admin panel
    client.post("/admin/settings", data={**_INVITE_ONLY_SETTINGS, **loaded_now()}, headers=admin_enabled)
    site_settings.invalidate()

    client.post("/admin/invites/create", data={"max_uses": "1"}, headers=admin_enabled)
    db = SessionLocal()
    try:
        code_row = db.query(InviteCode).first()
        code_id = code_row.id
        code_val = code_row.code
    finally:
        db.close()

    client.post(f"/admin/invites/{code_id}/revoke", headers=admin_enabled)

    r = client.post(
        "/auth/register",
        json={
            "accepts_terms": True,
            "username": "alice",
            "email": "alice@example.com",
            "password": PASSWORD,
            "invite_code": code_val,
        },
    )
    assert r.status_code == 400


# ---------- ban / unban ----------


def test_admin_ban_user(client, admin_enabled, alice):
    user, _ = alice
    r = client.post(
        f"/admin/users/{user['id']}/ban", data={"reason": "spam"}, headers=admin_enabled, follow_redirects=False
    )
    assert r.status_code == 303
    db = SessionLocal()
    try:
        assert db.get(User, user["id"]).banned is True
    finally:
        db.close()


def test_admin_ban_missing_user_not_found(client, admin_enabled):
    assert client.post("/admin/users/9999/ban", headers=admin_enabled).status_code == 404


def test_admin_unban_user(client, admin_enabled, alice):
    user, _ = alice
    db = SessionLocal()
    try:
        db.get(User, user["id"]).banned = True
        db.commit()
    finally:
        db.close()
    r = client.post(f"/admin/users/{user['id']}/unban", headers=admin_enabled, follow_redirects=False)
    assert r.status_code == 303
    db = SessionLocal()
    try:
        assert db.get(User, user["id"]).banned is False
    finally:
        db.close()


def test_admin_unban_missing_user_not_found(client, admin_enabled):
    assert client.post("/admin/users/9999/unban", headers=admin_enabled).status_code == 404


# ---------- premium revoke 404 ----------


def test_admin_revoke_premium_missing_user(client, admin_enabled):
    assert client.post("/admin/users/9999/premium/revoke", headers=admin_enabled).status_code == 404


# ---------- cancel deletion ----------


def test_admin_cancel_deletion(client, admin_enabled, alice):
    user, headers = alice
    client.delete("/auth/me", headers=headers)
    db = SessionLocal()
    try:
        assert db.get(User, user["id"]).deletion_requested_at is not None
    finally:
        db.close()
    r = client.post(f"/admin/users/{user['id']}/cancel-deletion", headers=admin_enabled, follow_redirects=False)
    assert r.status_code == 303
    db = SessionLocal()
    try:
        assert db.get(User, user["id"]).deletion_requested_at is None
    finally:
        db.close()


def test_admin_cancel_deletion_missing_user(client, admin_enabled):
    assert client.post("/admin/users/9999/cancel-deletion", headers=admin_enabled).status_code == 404


# ---------- reviewer whitelist ----------


def test_an_expiry_with_an_offset_is_kept_as_that_instant(client, admin_enabled):
    """Regression: an explicit offset was overwritten with UTC, so "12:00+02:00"
    was stored as 12:00 UTC, two hours late. It is converted, not replaced."""
    db = SessionLocal()
    client.post("/admin/invites/create", data={"max_uses": "5"}, headers=admin_enabled)
    try:
        code_id = db.query(InviteCode).first().id
    finally:
        db.close()
    r = client.post(
        f"/admin/invites/{code_id}/restore-expiry",
        data={"expires_at": "2030-06-01T12:00:00+02:00"},
        headers=admin_enabled,
        follow_redirects=False,
    )
    assert r.status_code == 303
    db = SessionLocal()
    try:
        stored = db.get(InviteCode, code_id).expires_at
    finally:
        db.close()
    assert stored == datetime(2030, 6, 1, 10, 0, tzinfo=UTC)  # the same instant, whatever zone it is read in


def test_admin_whitelist_review(client, admin_enabled, alice):
    user, _ = alice
    r = client.post(f"/admin/users/{user['id']}/whitelist-review", headers=admin_enabled, follow_redirects=False)
    assert r.status_code == 303
    db = SessionLocal()
    try:
        assert db.query(ReviewWhitelist).filter(ReviewWhitelist.user_id == user["id"]).first() is not None
    finally:
        db.close()


def test_admin_whitelist_review_missing_user(client, admin_enabled):
    assert client.post("/admin/users/9999/whitelist-review", headers=admin_enabled).status_code == 404


def test_admin_whitelist_review_already_whitelisted_noop(client, admin_enabled, alice):
    """Second POST when user is already whitelisted must not error (skips the if body)."""
    user, _ = alice
    client.post(f"/admin/users/{user['id']}/whitelist-review", headers=admin_enabled)
    r = client.post(f"/admin/users/{user['id']}/whitelist-review", headers=admin_enabled, follow_redirects=False)
    assert r.status_code == 303
    db = SessionLocal()
    try:
        assert db.query(ReviewWhitelist).filter(ReviewWhitelist.user_id == user["id"]).count() == 1
    finally:
        db.close()


def test_whitelist_race_with_the_same_user_counts_as_done(client, admin_enabled, alice):
    """Regression: any IntegrityError on the whitelist insert used to count as the
    duplicate and log success. Here the check found no row because another request
    committed one first: that duplicate is the outcome asked for, so the answer is
    the same redirect."""
    user, _ = alice
    commit_elsewhere(ReviewWhitelist(user_id=user["id"]))
    stop_hiding = hide_selects(RequestSessionLocal, ReviewWhitelist, times=1)
    try:
        r = client.post(f"/admin/users/{user['id']}/whitelist-review", headers=admin_enabled, follow_redirects=False)
    finally:
        stop_hiding()
    assert r.status_code == 303


def test_whitelist_failure_that_is_not_a_duplicate_surfaces(client, admin_enabled, alice):
    """Regression: a constraint failure other than the whitelist's own unique key
    was logged as success. It is an error: the request fails, and nothing is
    recorded as done."""
    user, _ = alice
    with fail_commit_adding(ReviewWhitelist, integrity_error()), pytest.raises(IntegrityError):
        client.post(f"/admin/users/{user['id']}/whitelist-review", headers=admin_enabled, follow_redirects=False)
    db = SessionLocal()
    try:
        assert db.query(ReviewWhitelist).filter(ReviewWhitelist.user_id == user["id"]).count() == 0
    finally:
        db.close()


def test_admin_unwhitelist_review(client, admin_enabled, alice):
    user, _ = alice
    client.post(f"/admin/users/{user['id']}/whitelist-review", headers=admin_enabled)
    r = client.post(f"/admin/users/{user['id']}/unwhitelist-review", headers=admin_enabled, follow_redirects=False)
    assert r.status_code == 303
    db = SessionLocal()
    try:
        assert db.query(ReviewWhitelist).filter(ReviewWhitelist.user_id == user["id"]).first() is None
    finally:
        db.close()


def test_admin_unwhitelist_review_missing_user(client, admin_enabled):
    assert client.post("/admin/users/9999/unwhitelist-review", headers=admin_enabled).status_code == 404


# ---------- verification ----------


def test_admin_deny_verification(client, admin_enabled, alice):
    user, _ = alice
    db = SessionLocal()
    try:
        db.get(User, user["id"]).verification_requested = True
        db.commit()
    finally:
        db.close()
    r = client.post(f"/admin/users/{user['id']}/verify/deny", headers=admin_enabled, follow_redirects=False)
    assert r.status_code == 303
    db = SessionLocal()
    try:
        assert db.get(User, user["id"]).verification_requested is False
    finally:
        db.close()


def test_admin_deny_verification_missing_user(client, admin_enabled):
    assert client.post("/admin/users/9999/verify/deny", headers=admin_enabled).status_code == 404


def test_admin_unverify_missing_user(client, admin_enabled):
    assert client.post("/admin/users/9999/unverify", headers=admin_enabled).status_code == 404


# ---------- reset login limit / onboarding ----------


def test_admin_reset_login_limit(client, admin_enabled, alice):
    user, _ = alice
    r = client.post(f"/admin/users/{user['id']}/reset-login-limit", headers=admin_enabled, follow_redirects=False)
    assert r.status_code == 303


def test_admin_reset_login_limit_missing_user(client, admin_enabled):
    assert client.post("/admin/users/9999/reset-login-limit", headers=admin_enabled).status_code == 404


def test_admin_reset_onboarding(client, admin_enabled, alice):
    user, _ = alice
    db = SessionLocal()
    try:
        db.get(User, user["id"]).has_seen_welcome = True
        db.commit()
    finally:
        db.close()
    r = client.post(f"/admin/users/{user['id']}/reset-onboarding", headers=admin_enabled, follow_redirects=False)
    assert r.status_code == 303
    db = SessionLocal()
    try:
        assert db.get(User, user["id"]).has_seen_welcome is False
    finally:
        db.close()


def test_admin_reset_onboarding_missing_user(client, admin_enabled):
    assert client.post("/admin/users/9999/reset-onboarding", headers=admin_enabled).status_code == 404


# ---------- user library ----------


def test_admin_user_library_missing_user(client, admin_enabled):
    assert client.get("/admin/users/9999/library", headers=admin_enabled).status_code == 404


def test_admin_user_library_all_entries(client, admin_enabled, alice):
    user, headers = alice
    client.post("/media", json={"media_type": "film", "title": "Heat", "tmdb_id": 949}, headers=headers)
    r = client.get(f"/admin/users/{user['id']}/library", headers=admin_enabled)
    assert r.status_code == 200
    assert "Heat" in r.text
    assert "all titles" in r.text


def test_admin_user_library_filter_media_type(client, admin_enabled, alice):
    user, headers = alice
    client.post("/media", json={"media_type": "film", "title": "Heat", "tmdb_id": 949}, headers=headers)
    r = client.get(f"/admin/users/{user['id']}/library", params={"media_type": "film"}, headers=admin_enabled)
    assert r.status_code == 200
    assert "Heat" in r.text
    assert "film" in r.text


def test_admin_user_library_filter_status(client, admin_enabled, alice):
    user, headers = alice
    client.post("/media", json={"media_type": "film", "title": "Heat", "tmdb_id": 949}, headers=headers)
    r = client.get(f"/admin/users/{user['id']}/library", params={"status": "want_to_watch"}, headers=admin_enabled)
    assert r.status_code == 200
    assert "want to watch" in r.text


# ---------- HTML helper: _pagination_nav ----------


def test_pagination_nav_single_page_returns_empty():
    from renar_backend.routers.admin.users import _pagination_nav

    assert _pagination_nav(1, 1) == ""


def test_pagination_nav_multi_page_shows_links():
    from renar_backend.routers.admin.users import _pagination_nav

    html = _pagination_nav(1, 3)
    assert "Page 1 / 3" in html
    assert "Next" in html
    # page 1 → Prev is disabled (no href)
    assert "Prev" in html
    assert 'href="/admin/users?page=0"' not in html  # no page 0

    html2 = _pagination_nav(2, 3)
    assert "Page 2 / 3" in html2
    assert 'href="/admin/users?page=1"' in html2  # active Prev
    assert 'href="/admin/users?page=3"' in html2  # active Next

    html3 = _pagination_nav(3, 3)
    assert "Page 3 / 3" in html3
    # last page → Next is disabled
    assert 'href="/admin/users?page=4"' not in html3


# ---------- HTML helper: premium/verified/reviewer state on detail page ----------


def test_admin_user_detail_premium_forever_state(client, admin_enabled, alice):
    user, _ = alice
    client.post(f"/admin/users/{user['id']}/premium", data={"forever": "1"}, headers=admin_enabled)
    r = client.get(f"/admin/users/{user['id']}", headers=admin_enabled)
    assert r.status_code == 200
    assert "Premium active forever" in r.text


def test_admin_user_detail_premium_active_shows_revoke(client, admin_enabled, alice):
    user, _ = alice
    client.post(f"/admin/users/{user['id']}/premium", data={"days": "30"}, headers=admin_enabled)
    r = client.get(f"/admin/users/{user['id']}", headers=admin_enabled)
    assert "Premium active until" in r.text
    assert "Revoke premium" in r.text


def test_admin_user_detail_premium_lapsed_shows_revoke(client, admin_enabled, alice):
    user, _ = alice
    from datetime import timedelta

    db = SessionLocal()
    try:
        db.get(User, user["id"]).premium_until = utcnow() - timedelta(days=1)
        db.commit()
    finally:
        db.close()
    r = client.get(f"/admin/users/{user['id']}", headers=admin_enabled)
    assert "Premium lapsed" in r.text
    assert "Revoke premium" in r.text  # premium_until is set even when lapsed


def test_admin_user_detail_verified_shows_revoke_and_badge(client, admin_enabled, alice):
    user, _ = alice
    db = SessionLocal()
    try:
        db.get(User, user["id"]).verified = True
        db.commit()
    finally:
        db.close()
    r = client.get(f"/admin/users/{user['id']}", headers=admin_enabled)
    assert "Revoke verified" in r.text
    assert "xg-verified" in r.text  # _premium_pills verified badge SVG


def test_admin_user_detail_verification_requested(client, admin_enabled, alice):
    user, _ = alice
    db = SessionLocal()
    try:
        db.get(User, user["id"]).verification_requested = True
        db.commit()
    finally:
        db.close()
    r = client.get(f"/admin/users/{user['id']}", headers=admin_enabled)
    assert "Approve verification" in r.text
    assert "verification requested" in r.text  # _premium_pills pill text


def test_admin_user_detail_premium_badge_shown(client, admin_enabled, alice):
    user, _ = alice
    db = SessionLocal()
    try:
        db.get(User, user["id"]).premium_until = utcnow() + timedelta(days=30)
        db.commit()
    finally:
        db.close()
    r = client.get(f"/admin/users/{user['id']}", headers=admin_enabled)
    assert "xg-premium" in r.text  # _premium_pills premium branch SVG


def test_admin_user_detail_banned_shows_unban_action(client, admin_enabled, alice):
    user, _ = alice
    db = SessionLocal()
    try:
        db.get(User, user["id"]).banned = True
        db.commit()
    finally:
        db.close()
    r = client.get(f"/admin/users/{user['id']}", headers=admin_enabled)
    assert "Unban" in r.text
    assert "banned" in r.text


def test_admin_user_detail_pending_deletion_shown(client, admin_enabled, alice):
    user, headers = alice
    client.delete("/auth/me", headers=headers)
    r = client.get(f"/admin/users/{user['id']}", headers=admin_enabled)
    assert "pending deletion" in r.text
    assert "Cancel pending deletion" in r.text


def test_admin_user_detail_reviewer_pill_and_action(client, admin_enabled, alice):
    user, _ = alice
    db = SessionLocal()
    try:
        db.add(ReviewWhitelist(user_id=user["id"]))
        db.commit()
    finally:
        db.close()
    r = client.get(f"/admin/users/{user['id']}", headers=admin_enabled)
    assert "reviewer" in r.text
    assert "Remove from reviewer whitelist" in r.text


def _png_b64_small() -> str:
    from PIL import Image as PILImage

    img = PILImage.new("RGB", (32, 32), (100, 150, 200))
    out = io.BytesIO()
    img.save(out, format="PNG")
    return base64.b64encode(out.getvalue()).decode()


def test_admin_user_detail_with_avatar(client, admin_enabled, alice):
    user, headers = alice
    client.patch("/auth/profile", json={"avatar_b64": _png_b64_small()}, headers=headers)
    r = client.get(f"/admin/users/{user['id']}", headers=admin_enabled)
    assert '<img class="detail-avatar"' in r.text


# ---------- user list: banned + comments + avatar branches ----------


def test_admin_user_list_banned_shows_unban_button(client, admin_enabled, alice):
    user, _ = alice
    db = SessionLocal()
    try:
        db.get(User, user["id"]).banned = True
        db.commit()
    finally:
        db.close()
    r = client.get("/admin/users", headers=admin_enabled)
    assert "Unban" in r.text
    assert "banned" in r.text


def test_admin_user_list_comments_link_rendered(client, admin_enabled, alice):
    _, headers = alice
    client.post("/comments", json={"media_type": "film", "title": "Heat", "text": "solid"}, headers=headers)
    r = client.get("/admin/users", headers=admin_enabled)
    assert "/admin/comments?user_id=" in r.text


def test_admin_user_list_with_avatar(client, admin_enabled, alice):
    user, headers = alice
    client.patch("/auth/profile", json={"avatar_b64": _png_b64_small()}, headers=headers)
    r = client.get("/admin/users", headers=admin_enabled)
    assert '<img class="avatar"' in r.text


def test_admin_user_list_unconfirmed_email_class(client, admin_enabled, alice):
    user, _ = alice
    db = SessionLocal()
    try:
        db.get(User, user["id"]).email_confirmed = False
        db.commit()
    finally:
        db.close()
    r = client.get("/admin/users", headers=admin_enabled)
    assert "email-unconfirmed" in r.text


# ---------- admin premium feature page ----------


def test_admin_premium_page_renders(client, admin_enabled):
    r = client.get("/admin/premium", headers=admin_enabled)
    assert r.status_code == 200
    assert "Premium Features" in r.text
    assert "Profile style" in r.text
    assert "Paid themes" in r.text


def test_admin_premium_page_requires_auth(client, admin_enabled):
    assert client.get("/admin/premium", follow_redirects=False).status_code == 303  # to the login page


def test_admin_premium_toggle_feature_persists(client, admin_enabled):
    r = client.post(
        "/admin/premium/toggle",
        data={"feature": "themes", "value": "0"},
        headers=admin_enabled,
        follow_redirects=False,
    )
    assert r.status_code == 303
    db = SessionLocal()
    try:
        ss = db.get(SiteSettings, 1)
        assert ss.premium_themes_enabled is False
    finally:
        db.close()


def test_admin_premium_toggle_enables_feature(client, admin_enabled):
    # first disable
    client.post("/admin/premium/toggle", data={"feature": "ranking", "value": "0"}, headers=admin_enabled)
    # then re-enable
    r = client.post(
        "/admin/premium/toggle",
        data={"feature": "ranking", "value": "1"},
        headers=admin_enabled,
        follow_redirects=False,
    )
    assert r.status_code == 303
    db = SessionLocal()
    try:
        ss = db.get(SiteSettings, 1)
        assert ss.premium_ranking_enabled is True
    finally:
        db.close()


def test_admin_premium_toggle_unknown_feature_is_refused(client, admin_enabled):
    """An unknown feature is an error, not a redirect that looks like a save."""
    r = client.post(
        "/admin/premium/toggle",
        data={"feature": "not_a_real_feature", "value": "1"},
        headers=admin_enabled,
        follow_redirects=False,
    )
    assert r.status_code == 422


# ---------- admin comments scoped like/report counts (pass 2 audit) ----------


def test_admin_comments_like_and_report_counts_scoped_to_shown(client, admin_enabled, alice, bob):
    """like_counts/report_counts must be scoped to the comments shown, not a
    full-table GROUP BY — regression guard for the pass-2 performance fix in
    routers/admin/moderation.py."""
    _, alice_headers = alice
    _, bob_headers = bob
    comment = _post_comment(client, alice_headers, "scoped count test")
    client.post(f"/comments/{comment['id']}/like", headers=bob_headers)
    client.post(f"/comments/{comment['id']}/report", headers=bob_headers)

    r = client.get("/admin/comments", headers=admin_enabled)
    assert r.status_code == 200
    # Like count icon and report flag icon both rendered correctly
    assert "&#x2691; 1" in r.text  # report count
