#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/07/19 00:00:00.000000
Revised: 2026/12/13 21:54:47.713946

Cloudflare Turnstile gate on /auth/register. Mocks the siteverify HTTP call
(no real network dependency in the suite) — verify_turnstile() itself is a
thin wrapper around that one call, so mocking it is exercising the same
code path a real Cloudflare response would hit.
"""

import logging
from datetime import timedelta

import httpx
import pytest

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


def _set_admin_toggle(enabled: bool) -> None:
    from renar_backend.site_settings import get_site_settings

    with SessionLocal() as db:
        get_site_settings(db).turnstile_enabled = enabled
        db.commit()


def _configure_turnstile(monkeypatch, *, siteverify: dict):
    """Enable Turnstile for one test and return a callable that restores the
    conftest default (keys empty, admin toggle off — see conftest.py)."""
    settings.prod_turnstile_site_key = "test-site-key"
    settings.prod_turnstile_secret_key = "test-secret-key"
    _set_admin_toggle(True)
    monkeypatch.setattr(turnstile_module.http_client, "post", lambda *a, **kw: _FakeResponse(siteverify))

    def cleanup():
        settings.prod_turnstile_site_key = ""
        settings.prod_turnstile_secret_key = ""
        _set_admin_toggle(False)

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


def test_register_unaffected_when_turnstile_is_switched_off_in_the_admin_panel(client):
    from renar_backend.site_settings import get_site_settings

    with SessionLocal() as db:
        get_site_settings(db).turnstile_enabled = False
        db.commit()
    try:
        r = client.post(
            "/auth/register",
            json={"accepts_terms": True, "username": "alice", "email": "alice@example.com", "password": PASSWORD},
        )
        assert r.status_code == 201, r.text
    finally:
        with SessionLocal() as db:
            get_site_settings(db).turnstile_enabled = True
            db.commit()


def test_register_refused_503_when_turnstile_is_on_without_keys(client):
    """Regression: an enabled Turnstile with no keys passed registrations
    unchecked. With the toggle on and no secret for this host, the answer is 503."""
    _set_admin_toggle(True)
    r = client.post(
        "/auth/register",
        json={"accepts_terms": True, "username": "alice", "email": "alice@example.com", "password": PASSWORD},
    )
    assert r.status_code == 503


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
    _set_admin_toggle(False)
    try:
        status_resp = client.get("/auth/registration-status")
        assert status_resp.json()["turnstile_site_key"] is None

        r = client.post(
            "/auth/register",
            json={"accepts_terms": True, "username": "alice", "email": "alice@example.com", "password": PASSWORD},
        )
        assert r.status_code == 201, r.text
    finally:
        _set_admin_toggle(True)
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


def test_verify_turnstile_without_a_secret_refuses_and_logs_an_error(caplog):
    """Regression: an enabled Turnstile with no secret for this host passed every
    registration unchecked. It now raises, and the log says so at ERROR."""
    from renar_backend.users.turnstile import TurnstileNotConfigured, verify_turnstile

    with caplog.at_level(logging.ERROR, logger="renar_backend.users.turnstile"), pytest.raises(TurnstileNotConfigured):
        verify_turnstile("", None, secret_key="")
    assert any(r.levelno == logging.ERROR and "no secret key" in r.getMessage() for r in caplog.records)


def test_register_is_refused_503_when_turnstile_has_no_secret_for_the_host(client, monkeypatch):
    cleanup = _configure_turnstile(monkeypatch, siteverify=SITEVERIFY_PASS)
    try:
        settings.prod_turnstile_secret_key = ""
        r = client.post(
            "/auth/register",
            json={"accepts_terms": True, "username": "alice", "email": "alice@example.com", "password": PASSWORD},
        )
        assert r.status_code == 503
        assert "no secret key" in r.json()["detail"]
    finally:
        cleanup()


def test_turnstile_widget_404_when_the_admin_toggle_is_off(client, monkeypatch):
    from renar_backend.site_settings import get_site_settings

    cleanup = _configure_turnstile(monkeypatch, siteverify=SITEVERIFY_PASS)
    try:
        session_id = client.post("/auth/turnstile-session").json()["session_id"]
        with SessionLocal() as db:
            get_site_settings(db).turnstile_enabled = False
            db.commit()
        r = client.get(f"/auth/turnstile-widget/{session_id}")
        assert r.status_code == 404
    finally:
        with SessionLocal() as db:
            get_site_settings(db).turnstile_enabled = True
            db.commit()
        cleanup()


def test_turnstile_callback_refuses_a_token_longer_than_cloudflare_allows(client, monkeypatch):
    from renar_backend.users.turnstile import MAX_TURNSTILE_TOKEN_LENGTH

    cleanup = _configure_turnstile(monkeypatch, siteverify=SITEVERIFY_PASS)
    try:
        session_id = client.post("/auth/turnstile-session").json()["session_id"]
        too_long = client.post(
            f"/auth/turnstile-callback/{session_id}", params={"token": "t" * (MAX_TURNSTILE_TOKEN_LENGTH + 1)}
        )
        assert too_long.status_code == 422
        at_limit = client.post(
            f"/auth/turnstile-callback/{session_id}", params={"token": "t" * MAX_TURNSTILE_TOKEN_LENGTH}
        )
        assert at_limit.status_code == 200
    finally:
        cleanup()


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


def test_siteverify_answer_that_is_a_json_list_fails_the_check(monkeypatch, caplog):
    answer = httpx.Response(200, json=["success"], request=httpx.Request("POST", "https://x"))
    monkeypatch.setattr(turnstile_module.http_client, "post", lambda *a, **kw: answer)
    assert turnstile_module.verify_turnstile("token", None, secret_key="secret") is False
    assert "isn't an object" in caplog.text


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


REGISTER = {"accepts_terms": True, "username": "alice", "email": "alice@example.com", "password": PASSWORD}


@pytest.mark.parametrize(("host", "peer"), [("localhost", "127.0.0.1"), ("127.0.0.1", "127.0.0.1"), ("[::1]", "::1")])
def test_a_local_dev_setup_without_keys_registers_without_a_check(host, peer, caplog):
    """The user's choice (2026-12-08): closed everywhere, but a request to this
    machine from this machine (a local dev setup has no Turnstile keys) skips
    the check, with a warning."""
    from fastapi.testclient import TestClient

    from renar_backend.main import app

    _set_admin_toggle(True)
    local = TestClient(app, base_url=f"http://{host}", client=(peer, 50000))
    with caplog.at_level(logging.WARNING, logger="renar_backend.routers.auth"):
        r = local.post("/auth/register", json=REGISTER)
    assert r.status_code == 201, r.text
    assert "skipping the check for a local request" in caplog.text


@pytest.mark.parametrize(("host", "peer"), [("localhost", "203.0.113.5"), ("testserver", "127.0.0.1")])
def test_only_both_sides_local_skip_the_check(host, peer):
    """The Host header is the client's to write: a remote peer naming localhost,
    or a local proxy (cloudflared) carrying a public name, still gets the 503."""
    from fastapi.testclient import TestClient

    from renar_backend.main import app

    _set_admin_toggle(True)
    remote = TestClient(app, base_url=f"http://{host}", client=(peer, 50000))
    assert remote.post("/auth/register", json=REGISTER).status_code == 503
