#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/07/20 13:10:00.000000
Revised: 2026/12/26 01:09:51.259938

Registration/email-change confirmation codes (users/email_confirmation.py,
routers/auth.py's /auth/confirm-email + /auth/resend-confirmation) and the
ranking-exploit fix they unblock (routers/stats.py._compute_ranking only
counting email_confirmed users). conftest.register()/make_user() auto-confirm
for the rest of the suite (see conftest._confirm_email) — these tests
register through the API directly to exercise the unconfirmed path itself.
"""

# File-size reason: one test module per area; splitting it by behaviour is tracked as B39.

import logging
import time
from concurrent.futures import ThreadPoolExecutor
from datetime import timedelta

import pytest
from _race_helpers import integrity_error
from _settings_helpers import loaded_now
from conftest import PASSWORD, admin_headers, hard_delete
from fastapi import HTTPException
from sqlalchemy.exc import IntegrityError

from renar_backend import site_settings
from renar_backend.config import settings
from renar_backend.database import SessionLocal
from renar_backend.models import AppCounters, EmailConfirmationCode, SiteSettings, User, utcnow
from renar_backend.users import accounts, mailer
from renar_backend.users import email_confirmation as ec

CODE = "424242"

# Every required field save_settings needs, minus the toggles under test —
# matches test_admin.py's payload shape.
_BASE_SETTINGS_PAYLOAD = {
    "registration_open": "1",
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


@pytest.fixture
def fixed_code(monkeypatch):
    """create_and_send_code calls generate_code() unqualified from inside its
    own module — patching the module attribute intercepts that call, so
    tests can know the plaintext code without ever seeing the (bcrypt-hashed)
    DB row's real value."""
    monkeypatch.setattr(ec, "generate_code", lambda: CODE)
    return CODE


def _raw_register(client, username: str = "alice", email: str | None = None) -> dict:
    r = client.post(
        "/auth/register",
        json={
            "accepts_terms": True,
            "username": username,
            "email": email or f"{username}@example.com",
            "password": PASSWORD,
        },
    )
    assert r.status_code == 201, r.text
    return r.json()


def _set_created_at(user_id: int, when) -> None:
    db = SessionLocal()
    try:
        db.get(User, user_id).created_at = when
        db.commit()
    finally:
        db.close()


def _get_user(user_id: int) -> User | None:
    db = SessionLocal()
    try:
        u = db.get(User, user_id)
        if u is not None:
            db.expunge(u)
        return u
    finally:
        db.close()


# ---------- register creates a pending code ----------


def test_register_creates_unconfirmed_user_with_pending_code(client):
    user = _raw_register(client)
    assert _get_user(user["id"]).email_confirmed is False

    db = SessionLocal()
    try:
        codes = db.query(EmailConfirmationCode).filter(EmailConfirmationCode.user_id == user["id"]).all()
    finally:
        db.close()
    assert len(codes) == 1
    assert codes[0].purpose == "register"
    assert codes[0].consumed_at is None


# ---------- confirm-email ----------


def test_confirm_email_with_correct_code_confirms(client, fixed_code):
    user = _raw_register(client)
    r = client.post("/auth/confirm-email", json={"username": "alice", "password": PASSWORD, "code": fixed_code})
    assert r.status_code == 200, r.text
    assert r.json()["status"] == "confirmed"
    assert _get_user(user["id"]).email_confirmed is True
    assert _get_user(user["id"]).email_confirmation_bypassed is False  # real OTP round trip, not a bypass


def test_a_code_mailed_before_an_admin_changed_the_address_confirms_nothing(client, admin_enabled, fixed_code):
    user = _raw_register(client)
    data = {"email": "other@example.com"}
    r = client.post(f"/admin/users/{user['id']}/edit", data=data, headers=admin_enabled, follow_redirects=False)
    assert r.status_code == 303
    r = client.post("/auth/confirm-email", json={"username": "alice", "password": PASSWORD, "code": fixed_code})
    assert r.status_code == 400
    assert (_get_user(user["id"]).email, _get_user(user["id"]).email_confirmed) == ("other@example.com", False)


def test_confirm_email_wrong_code_increments_attempts_and_fails(client, fixed_code):
    user = _raw_register(client)
    r = client.post("/auth/confirm-email", json={"username": "alice", "password": PASSWORD, "code": "000000"})
    assert r.status_code == 400
    assert _get_user(user["id"]).email_confirmed is False

    db = SessionLocal()
    try:
        code = db.query(EmailConfirmationCode).filter(EmailConfirmationCode.user_id == user["id"]).first()
        assert code.attempts == 1
    finally:
        db.close()


def test_confirm_email_expired_code_rejected(client, fixed_code):
    user = _raw_register(client)
    db = SessionLocal()
    try:
        code = db.query(EmailConfirmationCode).filter(EmailConfirmationCode.user_id == user["id"]).first()
        code.expires_at = utcnow() - timedelta(minutes=1)
        db.commit()
    finally:
        db.close()
    r = client.post("/auth/confirm-email", json={"username": "alice", "password": PASSWORD, "code": fixed_code})
    assert r.status_code == 400
    assert "expired" in r.json()["detail"].lower()


def test_confirm_email_too_many_attempts_burns_code(client, fixed_code):
    user = _raw_register(client)
    for _ in range(ec.MAX_ATTEMPTS):
        r = client.post("/auth/confirm-email", json={"username": "alice", "password": PASSWORD, "code": "000000"})
        assert r.status_code == 400
    # even the RIGHT code no longer works — the row was burned, not just the attempt
    r = client.post("/auth/confirm-email", json={"username": "alice", "password": PASSWORD, "code": fixed_code})
    assert r.status_code == 400
    assert "attempts" in r.json()["detail"].lower() or "new code" in r.json()["detail"].lower()
    assert _get_user(user["id"]).email_confirmed is False


def test_confirm_email_wrong_password_401(client, fixed_code):
    _raw_register(client)
    r = client.post("/auth/confirm-email", json={"username": "alice", "password": "wrong-password", "code": fixed_code})
    assert r.status_code == 401


def test_confirm_email_no_pending_confirmation_400(client, fixed_code):
    _raw_register(client)
    r = client.post("/auth/confirm-email", json={"username": "alice", "password": PASSWORD, "code": fixed_code})
    assert r.status_code == 200
    # already confirmed, prior code consumed — nothing left to confirm
    r2 = client.post("/auth/confirm-email", json={"username": "alice", "password": PASSWORD, "code": fixed_code})
    assert r2.status_code == 400


# ---------- resend-confirmation ----------


def test_resend_confirmation_invalidates_prior_code(client, monkeypatch):
    codes_issued = iter(["111111", "222222"])
    monkeypatch.setattr(ec, "generate_code", lambda: next(codes_issued))
    user = _raw_register(client)

    r = client.post("/auth/resend-confirmation", json={"username": "alice", "password": PASSWORD})
    assert r.status_code == 204

    db = SessionLocal()
    try:
        rows = (
            db.query(EmailConfirmationCode)
            .filter(EmailConfirmationCode.user_id == user["id"])
            .order_by(EmailConfirmationCode.created_at)
            .all()
        )
    finally:
        db.close()
    assert len(rows) == 2
    assert rows[0].consumed_at is not None  # the register code was invalidated
    assert rows[1].consumed_at is None

    # the OLD code no longer works even though it was never wrong/expired
    r = client.post("/auth/confirm-email", json={"username": "alice", "password": PASSWORD, "code": "111111"})
    assert r.status_code == 400
    # the NEW one does
    r = client.post("/auth/confirm-email", json={"username": "alice", "password": PASSWORD, "code": "222222"})
    assert r.status_code == 200


def test_resend_confirmation_throttled_after_limit(client, fixed_code, monkeypatch):
    monkeypatch.setattr(ec.settings, "abuse_guard_enabled", True)
    _raw_register(client)
    for _ in range(ec.RESEND_LIMIT):
        r = client.post("/auth/resend-confirmation", json={"username": "alice", "password": PASSWORD})
        assert r.status_code == 204
    r = client.post("/auth/resend-confirmation", json={"username": "alice", "password": PASSWORD})
    assert r.status_code == 429
    assert "Retry-After" in r.headers


def test_resend_confirmation_already_confirmed_400(client, fixed_code):
    _raw_register(client)
    client.post("/auth/confirm-email", json={"username": "alice", "password": PASSWORD, "code": fixed_code})
    r = client.post("/auth/resend-confirmation", json={"username": "alice", "password": PASSWORD})
    assert r.status_code == 400


# ---------- confirm-email-session / resend-confirmation-session (already
# logged in — e.g. a restored session, still inside the grace period) ----------


def _login_token(client, username: str = "alice", password: str = PASSWORD) -> str:
    r = client.post("/auth/login", data={"username": username, "password": password})
    assert r.status_code == 200, r.text
    return r.json()["access_token"]


def test_confirm_email_session_with_correct_code_confirms(client, fixed_code):
    user = _raw_register(client)
    token = _login_token(client)
    r = client.post(
        "/auth/confirm-email-session",
        json={"code": fixed_code},
        headers={"Authorization": f"Bearer {token}"},
    )
    assert r.status_code == 200, r.text
    assert r.json()["status"] == "confirmed"
    assert _get_user(user["id"]).email_confirmed is True


def test_confirm_email_session_wrong_code_fails(client, fixed_code):
    user = _raw_register(client)
    token = _login_token(client)
    r = client.post(
        "/auth/confirm-email-session",
        json={"code": "000000"},
        headers={"Authorization": f"Bearer {token}"},
    )
    assert r.status_code == 400
    assert _get_user(user["id"]).email_confirmed is False


def test_confirm_email_session_requires_auth(client, fixed_code):
    _raw_register(client)
    r = client.post("/auth/confirm-email-session", json={"code": fixed_code})
    assert r.status_code == 401


def test_resend_confirmation_session_invalidates_prior_code(client, monkeypatch):
    codes_issued = iter(["111111", "222222"])
    monkeypatch.setattr(ec, "generate_code", lambda: next(codes_issued))
    _raw_register(client)
    token = _login_token(client)

    r = client.post("/auth/resend-confirmation-session", headers={"Authorization": f"Bearer {token}"})
    assert r.status_code == 204

    # the OLD code no longer works, the NEW one does
    r = client.post(
        "/auth/confirm-email-session",
        json={"code": "111111"},
        headers={"Authorization": f"Bearer {token}"},
    )
    assert r.status_code == 400
    r = client.post(
        "/auth/confirm-email-session",
        json={"code": "222222"},
        headers={"Authorization": f"Bearer {token}"},
    )
    assert r.status_code == 200


def test_resend_confirmation_session_requires_auth(client):
    _raw_register(client)
    r = client.post("/auth/resend-confirmation-session")
    assert r.status_code == 401


# ---------- change-unconfirmed-email (fixing a typo before first confirm) ----------


def test_change_unconfirmed_email_before_first_confirm(client, monkeypatch):
    codes_issued = iter(["111111", "222222"])
    monkeypatch.setattr(ec, "generate_code", lambda: next(codes_issued))
    user = _raw_register(client, "alice", email="typo@example.com")

    r = client.post(
        "/auth/change-unconfirmed-email",
        json={"username": "alice", "password": PASSWORD, "email": "Fixed@Example.com"},
    )
    assert r.status_code == 200, r.text
    assert r.json()["email"] == "fixed@example.com"  # normalized
    assert _get_user(user["id"]).email == "fixed@example.com"

    # the OLD code (sent to the typo'd address) is dead; the new one confirms
    r = client.post("/auth/confirm-email", json={"username": "alice", "password": PASSWORD, "code": "111111"})
    assert r.status_code == 400
    r = client.post("/auth/confirm-email", json={"username": "alice", "password": PASSWORD, "code": "222222"})
    assert r.status_code == 200
    assert _get_user(user["id"]).email_confirmed is True


def test_change_unconfirmed_email_rejects_once_confirmed(client, fixed_code):
    _raw_register(client)
    client.post("/auth/confirm-email", json={"username": "alice", "password": PASSWORD, "code": fixed_code})
    r = client.post(
        "/auth/change-unconfirmed-email",
        json={"username": "alice", "password": PASSWORD, "email": "somewhere-else@example.com"},
    )
    assert r.status_code == 400


def test_change_unconfirmed_email_rejects_mid_two_step_change(client, monkeypatch):
    codes_issued = iter(["111111", "222222"])
    monkeypatch.setattr(ec, "generate_code", lambda: next(codes_issued))
    _raw_register(client)
    client.post("/auth/confirm-email", json={"username": "alice", "password": PASSWORD, "code": "111111"})
    headers = {
        "Authorization": "Bearer "
        + client.post("/auth/login", data={"username": "alice", "password": PASSWORD}).json()["access_token"]
    }
    client.patch("/auth/profile", json={"email": "changed@example.com"}, headers=headers)
    # pending_email is now set — the quick-edit shortcut must defer to the
    # two-step flow, not let a bare password redirect the account's email
    r = client.post(
        "/auth/change-unconfirmed-email",
        json={"username": "alice", "password": PASSWORD, "email": "attacker-picked@example.com"},
    )
    assert r.status_code == 400


def test_change_unconfirmed_email_rejects_taken_address(client, fixed_code):
    _raw_register(client, "alice")
    _raw_register(client, "bob")
    r = client.post(
        "/auth/change-unconfirmed-email",
        json={"username": "alice", "password": PASSWORD, "email": "bob@example.com"},
    )
    assert r.status_code == 409


# ---------- change-unconfirmed-email-session (same, but already logged in) ----------


def test_change_unconfirmed_email_session_before_first_confirm(client, monkeypatch):
    codes_issued = iter(["111111", "222222"])
    monkeypatch.setattr(ec, "generate_code", lambda: next(codes_issued))
    user = _raw_register(client, "alice", email="typo@example.com")
    token = _login_token(client)

    r = client.post(
        "/auth/change-unconfirmed-email-session",
        json={"email": "Fixed@Example.com"},
        headers={"Authorization": f"Bearer {token}"},
    )
    assert r.status_code == 200, r.text
    assert r.json()["email"] == "fixed@example.com"
    assert _get_user(user["id"]).email == "fixed@example.com"

    r = client.post(
        "/auth/confirm-email-session",
        json={"code": "222222"},
        headers={"Authorization": f"Bearer {token}"},
    )
    assert r.status_code == 200
    assert _get_user(user["id"]).email_confirmed is True


def test_change_unconfirmed_email_session_requires_auth(client):
    _raw_register(client)
    r = client.post("/auth/change-unconfirmed-email-session", json={"email": "new@example.com"})
    assert r.status_code == 401


def test_change_unconfirmed_email_session_rejects_once_confirmed(client, fixed_code):
    _raw_register(client)
    token = _login_token(client)
    client.post("/auth/confirm-email-session", json={"code": fixed_code}, headers={"Authorization": f"Bearer {token}"})
    r = client.post(
        "/auth/change-unconfirmed-email-session",
        json={"email": "somewhere-else@example.com"},
        headers={"Authorization": f"Bearer {token}"},
    )
    assert r.status_code == 400


# ---------- login grace period ----------


def test_login_within_grace_period_succeeds_unconfirmed(client):
    _raw_register(client)
    r = client.post("/auth/login", data={"username": "alice", "password": PASSWORD})
    assert r.status_code == 200


def test_login_after_grace_period_blocked(client):
    user = _raw_register(client)
    _set_created_at(user["id"], utcnow() - timedelta(days=site_settings.current().email_confirmation_grace_days + 1))
    r = client.post("/auth/login", data={"username": "alice", "password": PASSWORD})
    assert r.status_code == 403
    assert r.json()["detail"] == "email_not_confirmed"


def test_login_after_grace_period_succeeds_once_confirmed(client, fixed_code):
    user = _raw_register(client)
    client.post("/auth/confirm-email", json={"username": "alice", "password": PASSWORD, "code": fixed_code})
    _set_created_at(user["id"], utcnow() - timedelta(days=site_settings.current().email_confirmation_grace_days + 1))
    r = client.post("/auth/login", data={"username": "alice", "password": PASSWORD})
    assert r.status_code == 200


def test_account_still_blocked_at_login_past_grace(client):
    """A freshly registered, still-unconfirmed account is gated once its
    grace period elapses — no exemption applies."""
    user = _raw_register(client)
    _set_created_at(user["id"], utcnow() - timedelta(days=365))
    r = client.post("/auth/login", data={"username": "alice", "password": PASSWORD})
    assert r.status_code == 403


# ---------- /me's grace_days_remaining ----------


def test_me_grace_days_remaining_counts_down(client):
    grace_days = site_settings.current().email_confirmation_grace_days
    user = _raw_register(client)
    _set_created_at(user["id"], utcnow() - timedelta(days=2))
    headers = _login_headers(client, "alice")
    r = client.get("/auth/me", headers=headers)
    assert r.status_code == 200
    assert r.json()["grace_days_remaining"] == grace_days - 2


def test_me_grace_days_remaining_floors_at_zero(client):
    """Login itself is blocked once the grace period is fully spent (see
    test_login_after_grace_period_blocked) — but a login that lands exactly
    on the boundary, or an admin lengthening/shortening the grace period
    after the fact, could still put created_at further in the past than the
    current grace_days allows without the account having ever failed to log
    in. That must read as "0 days left", not a negative count."""
    user = _raw_register(client)
    _set_created_at(user["id"], utcnow() - timedelta(days=365))
    db = SessionLocal()
    try:
        db.get(User, user["id"]).email_confirmed = True  # bypass /auth/login's own grace-period block
        db.commit()
    finally:
        db.close()
    headers = _login_headers(client, "alice")  # token in hand; /me doesn't re-check confirmation status
    db = SessionLocal()
    try:
        db.get(User, user["id"]).email_confirmed = False
        db.commit()
    finally:
        db.close()
    r = client.get("/auth/me", headers=headers)
    assert r.status_code == 200
    assert r.json()["grace_days_remaining"] == 0


def test_me_grace_days_remaining_none_once_confirmed(client, fixed_code):
    _raw_register(client)
    client.post("/auth/confirm-email", json={"username": "alice", "password": PASSWORD, "code": fixed_code})
    headers = _login_headers(client, "alice")
    r = client.get("/auth/me", headers=headers)
    assert r.status_code == 200
    assert r.json()["grace_days_remaining"] is None


# ---------- email normalization ----------


def test_email_normalization_case_insensitive_duplicate(client):
    _raw_register(client, "alice", email="Alice@Example.com")
    r = client.post(
        "/auth/register",
        json={"accepts_terms": True, "username": "alice2", "email": "alice@example.com", "password": PASSWORD},
    )
    assert r.status_code == 409

    db = SessionLocal()
    try:
        stored = db.query(User).filter(User.username == "alice").first()
        assert stored.email == "alice@example.com"
    finally:
        db.close()


# ---------- two-step email change ----------


def _confirm_code(client, code: str):
    return client.post("/auth/confirm-email", json={"username": "alice", "password": PASSWORD, "code": code})


def _open_code_purpose(user_id: int) -> str:
    """The purpose of the user's newest code not used yet."""
    with SessionLocal() as db:
        return (
            db.query(EmailConfirmationCode)
            .filter(EmailConfirmationCode.user_id == user_id, EmailConfirmationCode.consumed_at.is_(None))
            .order_by(EmailConfirmationCode.created_at.desc())
            .first()
            .purpose
        )


def test_email_change_two_step_flow(client, monkeypatch):
    codes_issued = iter(["111111", "222222", "333333"])
    monkeypatch.setattr(ec, "generate_code", lambda: next(codes_issued))
    user = _raw_register(client)
    _confirm_code(client, "111111")
    token = client.post("/auth/login", data={"username": "alice", "password": PASSWORD}).json()["access_token"]
    assert _get_user(user["id"]).email_confirmed is True

    r = client.patch(
        "/auth/profile", json={"email": "alice-new@example.com"}, headers={"Authorization": f"Bearer {token}"}
    )
    assert r.status_code == 200
    changed = _get_user(user["id"])
    assert changed.email == "alice@example.com"  # not swapped yet
    assert changed.pending_email == "alice-new@example.com"
    assert changed.email_confirmed is True  # the current address still is confirmed
    # ...while clients are told a code is awaited, which is how they know to ask for it
    assert (r.json()["email_confirmed"], r.json()["pending_email"]) == (False, "alice-new@example.com")

    # step 1: the OLD address authorizes the change
    r = _confirm_code(client, "222222")
    assert (r.status_code, r.json()["status"]) == (200, "change_pending_new_email")
    assert _get_user(user["id"]).email == "alice@example.com"  # still not swapped

    # step 2: the NEW address confirms itself — a third code was generated
    # (change_authorize's own confirm call above already scheduled it)
    assert _open_code_purpose(user["id"]) == "change_confirm"
    r = _confirm_code(client, "333333")
    assert (r.status_code, r.json()["status"]) == (200, "confirmed")
    final = _get_user(user["id"])
    assert (final.email, final.pending_email, final.email_confirmed) == ("alice-new@example.com", None, True)


def test_a_completed_email_change_clears_the_bypassed_flag(client, monkeypatch):
    """Regression: an account confirmed while confirmation was off kept the
    "bypassed" mark after proving a new address with real codes."""
    codes_issued = iter(["111111", "222222", "333333"])
    monkeypatch.setattr(ec, "generate_code", lambda: next(codes_issued))
    user = _raw_register(client)
    _confirm_code(client, "111111")
    with SessionLocal() as db:
        db.get(User, user["id"]).email_confirmation_bypassed = True
        db.commit()
    token = client.post("/auth/login", data={"username": "alice", "password": PASSWORD}).json()["access_token"]
    r = client.patch(
        "/auth/profile", json={"email": "alice-new@example.com"}, headers={"Authorization": f"Bearer {token}"}
    )
    assert r.status_code == 200
    assert _confirm_code(client, "222222").json()["status"] == "change_pending_new_email"
    assert _confirm_code(client, "333333").json()["status"] == "confirmed"
    assert _get_user(user["id"]).email_confirmation_bypassed is False


# ---------- ranking exclusion (the actual exploit fix) ----------


def test_ranking_excludes_unconfirmed_users(client, fixed_code):
    alice = _raw_register(client, "alice")
    client.post("/auth/confirm-email", json={"username": "alice", "password": PASSWORD, "code": fixed_code})
    alice_headers = _login_headers(client, "alice")

    bob = _raw_register(client, "bob")  # never confirmed — the throwaway-account case
    bob_headers = _login_headers(client, "bob")

    db = SessionLocal()
    try:
        for uid in (alice["id"], bob["id"]):
            db.get(User, uid).premium_until = utcnow() + timedelta(days=30)
        db.commit()
    finally:
        db.close()

    client.post(
        "/media",
        json={"media_type": "film", "title": "Heat", "status": "completed", "runtime_minutes": 500},
        headers=bob_headers,
    )

    r = client.get("/stats/ranking", headers=alice_headers).json()
    # bob's 500 minutes would outrank alice's 0 if counted — but bob is
    # unconfirmed, so alice is #1 of 1, not #2 of 2.
    assert r["total_users"] == 1
    assert r["rank"] == 1

    db = SessionLocal()
    try:
        assert db.get(AppCounters, 1).total_users == 1
    finally:
        db.close()


def _login_headers(client, username: str) -> dict:
    r = client.post("/auth/login", data={"username": username, "password": PASSWORD})
    assert r.status_code == 200, r.text
    return {"Authorization": f"Bearer {r.json()['access_token']}"}


def test_ranking_counter_increments_when_user_confirms(client, fixed_code):
    _raw_register(client, "alice")
    db = SessionLocal()
    try:
        before = db.get(AppCounters, 1).total_users
    finally:
        db.close()
    assert before == 0

    client.post("/auth/confirm-email", json={"username": "alice", "password": PASSWORD, "code": fixed_code})

    db = SessionLocal()
    try:
        after = db.get(AppCounters, 1).total_users
    finally:
        db.close()
    assert after == 1


# ---------- account deletion with a pending code ----------


def test_self_delete_with_pending_confirmation_code_does_not_fkey_violate(client):
    """Regression: accounts.delete_account must clear EmailConfirmationCode
    rows before deleting the user, same as every other FK'd table — a fresh
    registration always has one pending row, so this is the common case, not
    an edge case."""
    user = _raw_register(client)
    hard_delete(user["id"])
    assert _get_user(user["id"]) is None


# ---------- cleanup loop ----------


def test_cleanup_removes_stale_unconfirmed_accounts(client):
    user = _raw_register(client)
    _set_created_at(user["id"], utcnow() - timedelta(days=site_settings.current().unconfirmed_account_cleanup_days + 1))

    db = SessionLocal()
    try:
        removed = ec.cleanup_unconfirmed_accounts(db)
    finally:
        db.close()
    assert removed == 1
    assert _get_user(user["id"]) is None


def test_cleanup_keeps_confirmed_accounts_regardless_of_age(client, fixed_code):
    user = _raw_register(client)
    client.post("/auth/confirm-email", json={"username": "alice", "password": PASSWORD, "code": fixed_code})
    _set_created_at(user["id"], utcnow() - timedelta(days=site_settings.current().unconfirmed_account_cleanup_days + 1))

    db = SessionLocal()
    try:
        removed = ec.cleanup_unconfirmed_accounts(db)
    finally:
        db.close()
    assert removed == 0
    assert _get_user(user["id"]) is not None


def test_cleanup_keeps_recent_unconfirmed_accounts(client):
    _raw_register(client)  # created "now" — well within CLEANUP_AFTER_DAYS
    db = SessionLocal()
    try:
        removed = ec.cleanup_unconfirmed_accounts(db)
    finally:
        db.close()
    assert removed == 0


# ---------- admin kill switch (email_confirmation_enabled) ----------


def _save_settings(client, **overrides) -> None:
    payload = dict(_BASE_SETTINGS_PAYLOAD) | overrides
    r = client.post(
        "/admin/settings", data={**payload, **loaded_now()}, headers=admin_headers(), follow_redirects=False
    )
    assert r.status_code == 303, r.text


def _enable_email_confirmation(client) -> None:
    _save_settings(client, email_confirmation_enabled="1")


def _disable_email_confirmation(client) -> None:
    _save_settings(client)


def test_new_registration_auto_confirmed_when_feature_disabled(client, admin_enabled):
    _disable_email_confirmation(client)
    user = _raw_register(client)
    assert _get_user(user["id"]).email_confirmed is True
    assert _get_user(user["id"]).email_confirmation_bypassed is True

    db = SessionLocal()
    try:
        codes = db.query(EmailConfirmationCode).filter(EmailConfirmationCode.user_id == user["id"]).count()
    finally:
        db.close()
    assert codes == 0  # no code created/sent — nothing to confirm


def test_disabling_feature_bulk_confirms_existing_unconfirmed_users(client, admin_enabled):
    user = _raw_register(client)  # feature still on by default — starts unconfirmed
    assert _get_user(user["id"]).email_confirmed is False
    assert _get_user(user["id"]).email_confirmation_bypassed is False

    before = SessionLocal()
    try:
        counter_before = before.get(AppCounters, 1).total_users
    finally:
        before.close()
    # the signed-in admin (admin_enabled's confirmed "root") may already count

    _disable_email_confirmation(client)

    assert _get_user(user["id"]).email_confirmed is True
    assert _get_user(user["id"]).email_confirmation_bypassed is True
    after = SessionLocal()
    try:
        assert after.get(AppCounters, 1).total_users == counter_before + 1  # trigger fired for the bulk UPDATE too
    finally:
        after.close()


def test_reenabling_feature_does_not_unconfirm_bulk_confirmed_users(client, admin_enabled):
    user = _raw_register(client)
    _disable_email_confirmation(client)
    assert _get_user(user["id"]).email_confirmed is True

    _enable_email_confirmation(client)
    assert _get_user(user["id"]).email_confirmed is True  # not retroactively re-locked

    db = SessionLocal()
    try:
        assert db.get(SiteSettings, 1).email_confirmation_enabled is True
    finally:
        db.close()


# ---------- voluntary confirmation for a bypassed account (profile's "Verify
# email" tile — see routers/auth.py's _resend_confirmation /
# _confirm_email_code and User.email_confirmation_bypassed's docstring) ----------


def test_bypassed_account_can_request_and_complete_voluntary_confirmation(client, admin_enabled, fixed_code):
    _disable_email_confirmation(client)
    user = _raw_register(client)
    assert _get_user(user["id"]).email_confirmed is True
    assert _get_user(user["id"]).email_confirmation_bypassed is True

    token = _login_token(client)
    r = client.post("/auth/resend-confirmation-session", headers={"Authorization": f"Bearer {token}"})
    assert r.status_code == 204, r.text

    r = client.post(
        "/auth/confirm-email-session",
        json={"code": fixed_code},
        headers={"Authorization": f"Bearer {token}"},
    )
    assert r.status_code == 200, r.text
    assert r.json()["status"] == "confirmed"
    assert _get_user(user["id"]).email_confirmed is True
    assert _get_user(user["id"]).email_confirmation_bypassed is False  # graduated to a real OTP round trip


def test_genuinely_confirmed_account_still_rejects_resend(client, fixed_code):
    """Contrast case: only a bypassed account gets the voluntary path — a
    real confirmation still can't be "resent" (nothing to prove twice)."""
    user = _raw_register(client)
    client.post("/auth/confirm-email", json={"username": "alice", "password": PASSWORD, "code": fixed_code})
    assert _get_user(user["id"]).email_confirmation_bypassed is False

    token = _login_token(client)
    r = client.post("/auth/resend-confirmation-session", headers={"Authorization": f"Bearer {token}"})
    assert r.status_code == 400


# ---------- email_confirmation internal unit tests ----------


def test_verify_code_invalid_hash_returns_false():
    """verify_code with a malformed bcrypt hash returns False —
    covers email_confirmation.py lines 125-126."""
    result = ec.verify_code("123456", "not-a-valid-bcrypt-hash")
    assert result is False


def test_send_confirmation_email_without_brevo_key_logs_and_returns(monkeypatch):
    """send_confirmation_email with no brevo_api_key returns without hitting
    the network."""
    from renar_backend.config import settings

    monkeypatch.setattr(settings, "brevo_api_key", "")
    # Just call it — should not raise and should not call http_client.post
    called = []
    monkeypatch.setattr(mailer.http_client, "post", lambda *a, **kw: called.append(True) or None)
    ec.send_confirmation_email("user@example.com", "123456", "register", user_id=7)
    assert called == []  # network was never called


def test_send_confirmation_email_http_status_error_logged(monkeypatch):
    """An HTTP 4xx/5xx from Brevo is logged without raising —
    covers email_confirmation.py lines 163-169."""
    import httpx

    from renar_backend.config import settings

    monkeypatch.setattr(settings, "brevo_api_key", "fake-api-key")

    class _BadResponse:
        status_code = 500
        text = "Internal Error"

        def raise_for_status(self):
            raise httpx.HTTPStatusError("500", request=None, response=self)

        def json(self):
            return {}

    monkeypatch.setattr(mailer.http_client, "post", lambda *a, **kw: _BadResponse())
    # Must not raise:
    ec.send_confirmation_email("user@example.com", "123456", "register", user_id=7)


def test_send_confirmation_email_http_error_logged(monkeypatch):
    """A network-level httpx.HTTPError from Brevo is logged without raising —
    covers email_confirmation.py lines 170-171."""
    import httpx

    from renar_backend.config import settings

    monkeypatch.setattr(settings, "brevo_api_key", "fake-api-key")

    def _raise(*a, **kw):
        raise httpx.ConnectError("timeout")

    monkeypatch.setattr(mailer.http_client, "post", _raise)
    # Must not raise:
    ec.send_confirmation_email("user@example.com", "123456", "register", user_id=7)


def test_prune_removes_old_resend_attempts():
    """_prune() removes entries older than the cutoff via popleft() —
    covers email_confirmation.py line 212."""
    import time
    from collections import deque

    dq = deque([time.time() - 400, time.time() - 400, time.time()])
    cutoff = time.time() - 300  # entries older than 300s are stale
    ec._prune(dq, cutoff)
    assert len(dq) == 1  # only the fresh entry remains


# ---------- a pending address change never costs the account ----------


@pytest.fixture
def changing(client, alice):
    """alice, confirmed long ago, with a change to another address pending."""
    user, headers = alice
    _set_created_at(user["id"], utcnow() - timedelta(days=365))
    r = client.patch("/auth/profile", json={"email": "new@example.com"}, headers=headers)
    assert r.status_code == 200, r.text
    return user, headers


def _cleanup() -> int:
    with SessionLocal() as db:
        return ec.cleanup_unconfirmed_accounts(db)


def _latest_unused(user_id: int) -> EmailConfirmationCode | None:
    with SessionLocal() as db:
        return (
            db.query(EmailConfirmationCode)
            .filter(EmailConfirmationCode.user_id == user_id, EmailConfirmationCode.consumed_at.is_(None))
            .order_by(EmailConfirmationCode.created_at.desc())
            .first()
        )


def test_abandoned_email_change_never_deletes_the_account(client, changing):
    user, _ = changing
    assert _cleanup() == 0
    assert _get_user(user["id"]) is not None


def test_pending_email_change_does_not_block_login(client, changing):
    r = client.post("/auth/login", data={"username": "alice", "password": PASSWORD})
    assert r.status_code == 200


def test_me_has_no_grace_countdown_for_a_pending_change(client, changing):
    _, headers = changing
    me = client.get("/auth/me", headers=headers).json()
    assert (me["email_confirmed"], me["grace_days_remaining"]) == (False, None)


def test_a_pending_change_does_not_shield_a_never_confirmed_account(client):
    user = _raw_register(client)
    r = client.patch("/auth/profile", json={"email": "new@example.com"}, headers=_login_headers(client, "alice"))
    assert r.status_code == 200
    _set_created_at(user["id"], utcnow() - timedelta(days=365))
    assert _cleanup() == 1


def test_current_address_cancels_a_pending_change_and_its_codes(client, changing, fixed_code):
    user, headers = changing
    r = client.patch("/auth/profile", json={"email": "Alice@Example.com"}, headers=headers)
    assert (r.status_code, r.json()["pending_email"], r.json()["email_confirmed"]) == (200, None, True)
    assert _get_user(user["id"]).pending_email is None
    assert _latest_unused(user["id"]).purpose == "register"  # the change's own code is void


@pytest.mark.regression
def test_saving_the_whole_profile_keeps_a_pending_change(client, changing):
    """The app's "Save changes" sends the untouched address with the rest."""
    user, headers = changing
    r = client.patch("/auth/profile", json={"username": "alice2", "email": "alice@example.com"}, headers=headers)
    assert (r.status_code, r.json()["pending_email"]) == (200, "new@example.com")
    assert _get_user(user["id"]).pending_email == "new@example.com"


def test_address_registered_by_someone_else_meanwhile_cancels_the_change(client, changing, monkeypatch):
    user, headers = changing
    _raw_register(client, "bob", email="new@example.com")
    with SessionLocal() as db:
        db.query(EmailConfirmationCode).filter(EmailConfirmationCode.user_id == user["id"]).delete()
        db.add(
            EmailConfirmationCode(
                user_id=user["id"],
                code_hash=ec.hash_code(CODE),
                purpose="change_confirm",
                expires_at=utcnow() + timedelta(hours=1),
            )
        )
        db.commit()
    r = client.post("/auth/confirm-email-session", json={"code": CODE}, headers=headers)
    assert (r.status_code, r.json()["detail"]) == (409, "Email already taken")
    row = _get_user(user["id"])
    assert (row.email, row.pending_email, row.email_confirmed) == ("alice@example.com", None, True)
    assert _latest_unused(user["id"]) is None


def test_a_non_duplicate_error_on_the_e_mail_change_is_raised_not_a_409(client, changing, monkeypatch, caplog):
    """Regression: every IntegrityError on the swap was reported as a taken address.
    Only a duplicate on the e-mail index is; any other is logged and raised, and
    the pending change is kept (the swap was rolled back)."""
    user, headers = changing
    _raw_register(client, "bob", email="new@example.com")
    with SessionLocal() as db:
        db.query(EmailConfirmationCode).filter(EmailConfirmationCode.user_id == user["id"]).delete()
        db.add(
            EmailConfirmationCode(
                user_id=user["id"],
                code_hash=ec.hash_code(CODE),
                purpose="change_confirm",
                expires_at=utcnow() + timedelta(hours=1),
            )
        )
        db.commit()
    monkeypatch.setattr("renar_backend.routers.auth.is_unique_violation", lambda *_: False)
    with caplog.at_level(logging.ERROR), pytest.raises(IntegrityError):
        client.post("/auth/confirm-email-session", json={"code": CODE}, headers=headers)
    assert "not a duplicate" in caplog.text
    assert _get_user(user["id"]).pending_email == "new@example.com"


def test_unconfirmed_address_taken_between_check_and_write_is_409(client, monkeypatch):
    _raw_register(client, "alice")
    _raw_register(client, "bob")
    monkeypatch.setattr("renar_backend.routers.auth._require_email_free", lambda email, db: None)
    r = client.post(
        "/auth/change-unconfirmed-email",
        json={"username": "alice", "password": PASSWORD, "email": "bob@example.com"},
    )
    assert (r.status_code, r.json()["detail"]) == (409, "Email already taken")


# ---------- code guessing and mail flooding ----------


@pytest.fixture
def guard_on(monkeypatch):
    monkeypatch.setattr(settings, "abuse_guard_enabled", True)
    ec._resend_attempts.clear()
    yield
    ec._resend_attempts.clear()


def test_fixing_the_address_is_throttled_like_resending(client, guard_on):
    _raw_register(client)
    body = {"username": "alice", "password": PASSWORD, "email": "fixed@example.com"}
    codes = [client.post("/auth/change-unconfirmed-email", json=body).status_code for _ in range(ec.RESEND_LIMIT + 1)]
    assert codes == [200] * ec.RESEND_LIMIT + [429]
    r = client.post("/auth/resend-confirmation", json={"username": "alice", "password": PASSWORD})
    assert r.status_code == 429  # one budget for every way to have a code sent
    assert int(r.headers["Retry-After"]) > 0


def test_starting_address_changes_is_throttled_even_across_a_rename(client, alice, guard_on):
    _, headers = alice
    for n in range(ec.RESEND_LIMIT):
        r = client.patch("/auth/profile", json={"email": f"new{n}@example.com"}, headers=headers)
        assert r.status_code == 200
    r = client.patch("/auth/profile", json={"username": "alice2", "email": "more@example.com"}, headers=headers)
    assert r.status_code == 429
    assert client.get("/auth/me", headers=headers).json()["username"] == "alice"  # nothing half-applied


def test_parallel_wrong_guesses_each_count(client):
    user = _raw_register(client)

    def _guess(_) -> int:
        with SessionLocal() as db:
            try:
                ec.claim_code(db, db.get(User, user["id"]), "not-it")
            except HTTPException as exc:
                return exc.status_code

    with ThreadPoolExecutor(6) as pool:
        assert list(pool.map(_guess, range(6))) == [400] * 6
    assert _latest_unused(user["id"]).attempts == 6


# ---------- the purge jobs ----------


def test_account_confirmed_while_the_cleanup_runs_is_kept(client, monkeypatch):
    first, second = _raw_register(client, "alice"), _raw_register(client, "bob")
    for user in (first, second):
        _set_created_at(user["id"], utcnow() - timedelta(days=365))
    original = accounts.delete_account
    other = {first["id"]: second["id"], second["id"]: first["id"]}

    def _confirm_the_other(user, db):
        with SessionLocal() as elsewhere:
            elsewhere.get(User, other[user.id]).email_confirmed = True
            elsewhere.commit()
        original(user, db)

    monkeypatch.setattr(accounts, "delete_account", _confirm_the_other)
    assert _cleanup() == 1
    assert [_get_user(u["id"]) is None for u in (first, second)].count(True) == 1


def test_one_undeletable_account_does_not_keep_the_rest(client, monkeypatch, caplog):
    first, second = _raw_register(client, "alice"), _raw_register(client, "bob")
    for user in (first, second):
        _set_created_at(user["id"], utcnow() - timedelta(days=365))
    original = accounts.delete_account

    def _fail_for_first(user, db):
        if user.id == first["id"]:
            raise integrity_error()
        original(user, db)

    monkeypatch.setattr(accounts, "delete_account", _fail_for_first)
    with pytest.raises(accounts.AccountPurgeError, match="1 accounts not deleted"):
        _cleanup()
    assert _get_user(second["id"]) is None
    assert f"could not delete account id={first['id']}" in caplog.text


# ---------- what the logs may say ----------


def test_unsent_code_is_never_logged_at_any_level(monkeypatch, caplog):
    """Regression: the code was logged at DEBUG whenever BREVO_API_KEY was unset,
    and a log reader could confirm the account with it. No level shows it now."""
    monkeypatch.setattr(settings, "brevo_api_key", "")
    with caplog.at_level(logging.DEBUG, logger=ec.__name__):
        ec.send_confirmation_email("user@example.com", "123456", "register", user_id=7)
    assert "123456" not in caplog.text
    assert "user@example.com" not in caplog.text


def test_unsent_mail_says_that_sending_is_not_configured(monkeypatch, caplog):
    monkeypatch.setattr(settings, "brevo_api_key", "")
    with caplog.at_level(logging.DEBUG, logger=ec.__name__):
        ec.send_confirmation_email("user@example.com", "123456", "register", user_id=7)
    [warning] = [r for r in caplog.records if r.levelno == logging.WARNING]
    assert "not configured" in warning.getMessage() and "BREVO_API_KEY" in warning.getMessage()
    assert "user id=7" in warning.getMessage() and "(register)" in warning.getMessage()


def test_a_configured_send_hands_the_code_to_the_mailer_and_never_logs_it(monkeypatch, caplog):
    monkeypatch.setattr(settings, "brevo_api_key", "fake-api-key")
    sent = []
    monkeypatch.setattr(ec.mailer, "deliver", lambda *args, **kwargs: sent.append((args, kwargs)))
    with caplog.at_level(logging.DEBUG, logger=ec.__name__):
        ec.send_confirmation_email("user@example.com", "123456", "register", user_id=7)
    assert sent and "123456" in sent[0][0][2] + str(sent[0][1])
    assert "123456" not in caplog.text


@pytest.mark.parametrize("api_key", ["", "key"])
def test_mailer_never_logs_the_address(monkeypatch, caplog, api_key):
    import httpx

    response = httpx.Response(400, text="user@example.com is blocked", request=httpx.Request("POST", "https://x"))
    monkeypatch.setattr(settings, "brevo_api_key", api_key)
    monkeypatch.setattr(mailer.http_client, "post", lambda *a, **kw: response)
    with caplog.at_level(logging.DEBUG):
        mailer.deliver("user@example.com", "subject", "<p></p>", text="text")
    assert caplog.records
    assert "user@example.com" not in caplog.text


def test_registration_logs_carry_ids_not_what_was_typed(client, caplog):
    with caplog.at_level(logging.DEBUG, logger="renar_backend.routers.auth"):
        user = _raw_register(client, "typedname")
        _ = client.post(
            "/auth/register",
            json={"accepts_terms": True, "username": "typedname", "email": "t2@example.com", "password": PASSWORD},
        )
    assert f"id={user['id']}" in caplog.text
    assert "registration rejected" in caplog.text
    assert "typedname" not in caplog.text


def test_simultaneous_resends_never_pass_the_limit(guard_on, monkeypatch):
    """Twelve requests at once for one account: exactly RESEND_LIMIT get a slot.
    A slow prune widens the window the old unlocked check lost the race in."""
    real_prune = ec._prune

    def slow_prune(dq, cutoff):
        time.sleep(0.01)
        real_prune(dq, cutoff)

    monkeypatch.setattr(ec, "_prune", slow_prune)

    def claim(_):
        try:
            ec.claim_send_slot(4242)
        except HTTPException:
            return False
        return True

    with ThreadPoolExecutor(max_workers=12) as pool:
        granted = sum(pool.map(claim, range(12)))
    assert granted == ec.RESEND_LIMIT
