#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/07/19 00:00:00.000000
Revised: 2026/12/01 10:28:36.670620

Cloudflare Turnstile gate on /auth/register. Mocks the siteverify HTTP call
(no real network dependency in the suite) — verify_turnstile() itself is a
thin wrapper around that one call, so mocking it is exercising the same
code path a real Cloudflare response would hit.
"""

import logging
from datetime import timedelta

import httpx

from renar_backend.config import settings
from renar_backend.database import SessionLocal
from renar_backend.models import TurnstileWidgetSession, utcnow
from renar_backend.users import turnstile as turnstile_module

_SOLVED = "resolved"  # a widget session's token once the check is passed

PASSWORD = "password123"


class _FakeResponse:
    def __init__(self, payload: dict):
        self._payload = payload

    def raise_for_status(self):
        pass

    def json(self):
        return self._payload


SITEVERIFY_PASS = {"success": True}
SITEVERIFY_FAIL = {"success": False}


def _configure_turnstile(monkeypatch, *, siteverify: dict):
    """Enable Turnstile for one test and return a callable that restores the
    conftest default (unconfigured — see conftest.py's env setup)."""
    settings.prod_turnstile_site_key = "test-site-key"
    settings.prod_turnstile_secret_key = "test-secret-key"
    monkeypatch.setattr(turnstile_module.http_client, "post", lambda *a, **kw: _FakeResponse(siteverify))

    def cleanup():
        settings.prod_turnstile_site_key = ""
        settings.prod_turnstile_secret_key = ""

    return cleanup


def test_registration_status_exposes_site_key_when_configured(client, monkeypatch):
    cleanup = _configure_turnstile(monkeypatch, siteverify=SITEVERIFY_PASS)
    try:
        r = client.get("/auth/registration-status")
        assert r.status_code == 200
        assert r.json()["turnstile_site_key"] == "test-site-key"
    finally:
        cleanup()


def test_registration_status_hides_site_key_when_unconfigured(client):
    r = client.get("/auth/registration-status")
    assert r.status_code == 200
    assert r.json()["turnstile_site_key"] is None


def test_register_rejects_missing_token_when_configured(client, monkeypatch):
    cleanup = _configure_turnstile(monkeypatch, siteverify=SITEVERIFY_PASS)
    try:
        r = client.post(
            "/auth/register",
            json={"accepts_terms": True, "username": "alice", "email": "alice@example.com", "password": PASSWORD},
        )
        assert r.status_code == 400
        assert "verification" in r.json()["detail"].lower()
    finally:
        cleanup()


def test_register_rejects_failed_verification(client, monkeypatch):
    cleanup = _configure_turnstile(monkeypatch, siteverify=SITEVERIFY_FAIL)
    try:
        r = client.post(
            "/auth/register",
            json={
                "accepts_terms": True,
                "username": "alice",
                "email": "alice@example.com",
                "password": PASSWORD,
                "turnstile_token": "bogus-token",
            },
        )
        assert r.status_code == 400
    finally:
        cleanup()


def test_register_succeeds_with_valid_token(client, monkeypatch):
    cleanup = _configure_turnstile(monkeypatch, siteverify=SITEVERIFY_PASS)
    try:
        r = client.post(
            "/auth/register",
            json={
                "accepts_terms": True,
                "username": "alice",
                "email": "alice@example.com",
                "password": PASSWORD,
                "turnstile_token": "good-token",
            },
        )
        assert r.status_code == 201, r.text
    finally:
        cleanup()


def test_register_unaffected_when_turnstile_unconfigured(client):
    # No monkeypatch, no configured keys — same as every other pre-existing
    # register test: the check is a no-op when TURNSTILE_SECRET_KEY is empty.
    r = client.post(
        "/auth/register",
        json={"accepts_terms": True, "username": "alice", "email": "alice@example.com", "password": PASSWORD},
    )
    assert r.status_code == 201, r.text


def test_turnstile_session_404_when_unconfigured(client):
    r = client.post("/auth/turnstile-session")
    assert r.status_code == 404


def test_turnstile_session_returns_session_and_site_key_when_configured(client, monkeypatch):
    cleanup = _configure_turnstile(monkeypatch, siteverify=SITEVERIFY_PASS)
    try:
        r = client.post("/auth/turnstile-session")
        assert r.status_code == 200
        body = r.json()
        assert body["site_key"] == "test-site-key"
        assert len(body["session_id"]) > 10
    finally:
        cleanup()


def test_turnstile_widget_serves_html_with_site_key(client, monkeypatch):
    cleanup = _configure_turnstile(monkeypatch, siteverify=SITEVERIFY_PASS)
    try:
        session_id = client.post("/auth/turnstile-session").json()["session_id"]
        r = client.get(f"/auth/turnstile-widget/{session_id}")
        assert r.status_code == 200
        assert 'data-sitekey="test-site-key"' in r.text
        assert "challenges.cloudflare.com/turnstile/v0/api.js" in r.text
    finally:
        cleanup()


def test_turnstile_widget_404_for_unknown_session(client, monkeypatch):
    cleanup = _configure_turnstile(monkeypatch, siteverify=SITEVERIFY_PASS)
    try:
        r = client.get("/auth/turnstile-widget/does-not-exist")
        assert r.status_code == 404
    finally:
        cleanup()


def test_turnstile_token_roundtrip_via_callback(client, monkeypatch):
    """The widget page's own JS hits turnstile-callback; the register screen
    polls turnstile-token — this is that round trip end to end."""
    cleanup = _configure_turnstile(monkeypatch, siteverify=SITEVERIFY_PASS)
    try:
        session_id = client.post("/auth/turnstile-session").json()["session_id"]

        r = client.get(f"/auth/turnstile-token/{session_id}")
        assert r.json()["token"] is None

        r = client.post(f"/auth/turnstile-callback/{session_id}", params={"token": "resolved-abc"})
        assert r.status_code == 200

        r = client.get(f"/auth/turnstile-token/{session_id}")
        assert r.json()["token"] == "resolved-abc"

        # token consumed on first successful poll — the session shouldn't
        # linger and answer the same token again
        r = client.get(f"/auth/turnstile-token/{session_id}")
        assert r.json()["token"] is None
    finally:
        cleanup()


def test_turnstile_callback_404_for_unknown_session(client, monkeypatch):
    cleanup = _configure_turnstile(monkeypatch, siteverify=SITEVERIFY_PASS)
    try:
        r = client.post("/auth/turnstile-callback/does-not-exist", params={"token": "x"})
        assert r.status_code == 404
    finally:
        cleanup()


def test_turnstile_enabled_flag_off_disables_check_even_with_keys_set(client, monkeypatch):
    """TURNSTILE_ENABLED=false must be a real off switch, independent of
    whether the keys are still populated — see config.py's own docstring on
    why the flag exists separately from the keys."""
    cleanup = _configure_turnstile(monkeypatch, siteverify=SITEVERIFY_PASS)
    settings.turnstile_enabled = False
    try:
        status_resp = client.get("/auth/registration-status")
        assert status_resp.json()["turnstile_site_key"] is None

        r = client.post(
            "/auth/register",
            json={"accepts_terms": True, "username": "alice", "email": "alice@example.com", "password": PASSWORD},
        )
        assert r.status_code == 201, r.text
    finally:
        settings.turnstile_enabled = True
        cleanup()


def test_registration_status_is_not_cacheable(client):
    """A carrier/ISP transparent proxy caching this response for even a few
    minutes would mean an admin's Turnstile toggle doesn't reliably take
    effect — see docs on this endpoint. Applies regardless of whether
    Turnstile is configured, so no monkeypatching needed here."""
    r = client.get("/auth/registration-status")
    assert r.headers["cache-control"] == "no-store"


def test_turnstile_token_is_not_cacheable(client, monkeypatch):
    """Even more important than registration-status: a cached stale
    {"token": null} would make the register screen's poll loop wait out its
    full timeout after the widget already resolved."""
    cleanup = _configure_turnstile(monkeypatch, siteverify=SITEVERIFY_PASS)
    try:
        session_id = client.post("/auth/turnstile-session").json()["session_id"]
        r = client.get(f"/auth/turnstile-token/{session_id}")
        assert r.headers["cache-control"] == "no-store"
    finally:
        cleanup()


def test_turnstile_widget_page_is_not_cacheable(client, monkeypatch):
    cleanup = _configure_turnstile(monkeypatch, siteverify=SITEVERIFY_PASS)
    try:
        session_id = client.post("/auth/turnstile-session").json()["session_id"]
        r = client.get(f"/auth/turnstile-widget/{session_id}")
        assert r.headers["cache-control"] == "no-store"
    finally:
        cleanup()


def test_verify_turnstile_without_a_secret_lets_through_but_warns(caplog):
    from renar_backend.users.turnstile import verify_turnstile

    with caplog.at_level(logging.WARNING, logger="renar_backend.users.turnstile"):
        assert verify_turnstile("", None, secret_key="") is True
    assert "no secret key" in caplog.text


def test_verify_turnstile_switched_off_is_silent(caplog):
    from renar_backend.users.turnstile import verify_turnstile

    with caplog.at_level(logging.WARNING, logger="renar_backend.users.turnstile"):
        assert verify_turnstile("", None, secret_key=None) is True
    assert caplog.text == ""


def test_verify_turnstile_without_remote_ip_omits_remoteip_field(monkeypatch):
    """verify_turnstile with remote_ip=None skips the remoteip field —
    covers turnstile.py line 57->60 (if remote_ip: False branch)."""
    from renar_backend.users.turnstile import verify_turnstile

    captured = {}

    def fake_post(url, data=None, **kw):
        captured["data"] = data

        class R:
            def raise_for_status(self):
                pass

            def json(self):
                return {"success": True}

        return R()

    monkeypatch.setattr(turnstile_module.http_client, "post", fake_post)
    result = verify_turnstile("token", None, secret_key="secret")
    assert result is True
    assert "remoteip" not in captured["data"]


def test_verify_turnstile_http_error_returns_false(monkeypatch):
    """An httpx.HTTPError during siteverify returns False —
    covers turnstile.py lines 63-65."""
    import httpx

    from renar_backend.users.turnstile import verify_turnstile

    def _raise(*a, **kw):
        raise httpx.ConnectError("timeout")

    monkeypatch.setattr(turnstile_module.http_client, "post", _raise)
    result = verify_turnstile("token", "1.2.3.4", secret_key="secret")
    assert result is False


def test_widget_html_standalone_renders_branded_card(monkeypatch):
    """widget_html with standalone=True renders the branded standalone page —
    covers turnstile.py lines 174-191."""
    from renar_backend.users.turnstile import standalone_widget_html

    html = standalone_widget_html("test-site-key", "sess123", "dark")
    assert "rn-card" in html
    assert "rn-brand" in html
    assert "Verify you" in html
    assert "window.close" in html
    assert "sess123" in html


def test_siteverify_answer_that_is_not_json_fails_the_check(monkeypatch, caplog):
    answer = httpx.Response(200, text="<html>", request=httpx.Request("POST", "https://x"))
    monkeypatch.setattr(turnstile_module.http_client, "post", lambda *a, **kw: answer)
    assert turnstile_module.verify_turnstile("token", None, secret_key="secret") is False
    assert "isn't JSON" in caplog.text


def test_expired_widget_session_is_unknown_before_it_is_purged(client):
    with SessionLocal() as db:
        session_id = turnstile_module.new_widget_session(db)
        assert turnstile_module.widget_session_exists(db, session_id)
        row = db.get(TurnstileWidgetSession, session_id)
        row.token = _SOLVED
        row.created_at = utcnow() - timedelta(seconds=turnstile_module._WIDGET_SESSION_TTL_SECONDS + 1)
        db.commit()
        assert not turnstile_module.widget_session_exists(db, session_id)
        assert turnstile_module.get_widget_token(db, session_id) is None
        assert turnstile_module.set_widget_token(db, session_id, "late") is False
