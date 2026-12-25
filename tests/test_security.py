#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/07/07 13:25:16.707791
Revised: 2026/12/25 13:04:34.212190

AbuseGuardMiddleware + login backoff: what gets stopped, and — just as
important for a commercial deployment — what must never be flagged.

The main app runs with the guard disabled (see conftest), so these tests
build a minimal app of their own with the middleware attached.
"""

# File-size reason: one test module per area; splitting it by behaviour is tracked as B39.

import threading
import time
import uuid
from concurrent.futures import ThreadPoolExecutor
from datetime import timedelta
from pathlib import Path
from types import SimpleNamespace

import jwt
import pytest
from _waits import PATIENCE_S
from fastapi import FastAPI, HTTPException
from fastapi.responses import JSONResponse
from fastapi.testclient import TestClient

from renar_backend import site_settings
from renar_backend.config import settings
from renar_backend.database import SessionLocal
from renar_backend.models import BannedIP, Strike, utcnow
from renar_backend.users import security
from renar_backend.users.security import (
    AbuseGuardMiddleware,
    OriginCheckMiddleware,
    SecurityHeadersMiddleware,
    check_guess_allowed,
    check_password_attempt_allowed,
    note_login_failure,
    reserve_guess,
    reserve_password_attempt,
)


def make_client() -> TestClient:
    app = FastAPI()
    app.add_middleware(AbuseGuardMiddleware)

    @app.get("/")
    def home():
        return {"ok": True}

    @app.get("/health")
    def health():
        return {"ok": True}

    @app.get("/favicon.ico")
    def favicon():
        return {"ok": True}

    @app.get("/media/{item_id}")
    def media(item_id: int):
        raise HTTPException(status_code=404, detail="No such item")

    @app.post("/auth/login")
    def login():
        return {"ok": True}

    @app.post("/auth/register")
    def register():
        return {"ok": True}

    return TestClient(app)


@pytest.fixture(autouse=True)
def guard_settings(monkeypatch):
    """Small limits so tests don't need thousands of requests."""
    monkeypatch.setattr(settings, "abuse_guard_enabled", True)
    monkeypatch.setattr(settings, "rate_limit_per_minute", 20)
    monkeypatch.setattr(settings, "flood_ban_per_minute", 40)
    monkeypatch.setattr(settings, "auth_rate_limit_per_minute", 5)
    monkeypatch.setattr(settings, "register_per_hour_per_ip", 3)
    monkeypatch.setattr(settings, "login_backoff_threshold", 3)
    monkeypatch.setattr(settings, "login_backoff_account_threshold", 6)
    monkeypatch.setattr(settings, "login_backoff_minutes", 15)
    monkeypatch.setattr(settings, "probe_ban_threshold", 4)
    monkeypatch.setattr(settings, "probe_window_minutes", 10)
    monkeypatch.setattr(settings, "ban_minutes", 60)
    # module-level trackers must not leak between tests (_fresh_db already
    # emptied the banned_ips table; reset the in-memory mirror to match)
    security._login_failures_by_key.clear()
    security._login_failures_by_account.clear()
    security._permabanned.clear()
    security._permabans_loaded = False


# --- what must never be flagged -------------------------------------------


def test_normal_traffic_passes():
    client = make_client()
    assert all(client.get("/").status_code == 200 for _ in range(15))


def test_endpoint_404s_are_not_probes():
    """A real route answering 404 (deleted item, stale link) never bans."""
    client = make_client()
    codes = [client.get(f"/media/{i}").status_code for i in range(10)]
    assert codes == [404] * 10
    assert client.get("/").status_code == 200


def test_valid_token_404s_are_not_probes():
    """An outdated app calling removed endpoints must not get users banned."""
    client = make_client()
    token = jwt.encode({"sub": "1"}, settings.secret_key, algorithm="HS256")
    headers = {"Authorization": f"Bearer {token}"}
    codes = [client.get(f"/gone-endpoint-{i}", headers=headers).status_code for i in range(6)]
    assert codes == [404] * 6
    assert client.get("/").status_code == 200


def test_soft_rate_limit_throttles_without_ban():
    """An office/CGNAT burst gets 429s, recovers, and is never banned."""
    client = make_client()
    codes = [client.get("/").status_code for _ in range(25)]
    assert codes[:20] == [200] * 20
    assert set(codes[20:]) == {429}
    # not banned: uncounted endpoints still answer
    assert client.get("/health").status_code == 200


def test_health_checks_are_uncounted():
    client = make_client()
    assert all(client.get("/health").status_code == 200 for _ in range(30))
    assert client.get("/").status_code == 200


# --- what gets stopped ------------------------------------------------------


def test_flood_gets_banned():
    client = make_client()
    codes = [client.get("/").status_code for _ in range(41)]
    assert codes[-1] == 429
    # banned now: even uncounted endpoints refuse
    assert client.get("/health").status_code == 429


def test_unknown_path_probing_gets_banned():
    client = make_client()
    codes = [client.get(f"/no-such-path-{i}").status_code for i in range(4)]
    assert codes == [404] * 4
    assert client.get("/").status_code == 429


def test_invalid_token_does_not_shield_probing():
    client = make_client()
    headers = {"Authorization": "Bearer garbage"}
    for i in range(4):
        client.get(f"/no-such-path-{i}", headers=headers)
    assert client.get("/").status_code == 429


def test_honeypot_instant_permanent_ban():
    client = make_client()
    r = client.get("/.env")
    assert r.status_code == 404  # trap looks like any other missing path
    assert client.get("/").status_code == 403

    # the ban was persisted, with the trap path recorded
    with SessionLocal() as db:
        ban = db.query(BannedIP).filter(BannedIP.ip == "testclient").one()
        assert "/.env" in ban.reason


def test_a_honeypot_ban_the_database_refuses_still_answers_404_and_bans(monkeypatch, caplog):
    """Regression: a failed ban write raised into the bait request as a 500,
    telling the scanner the path was a trap."""

    def _refused(ip, reason):
        raise RuntimeError("database unreachable")

    monkeypatch.setattr(security, "_persist_permaban", _refused)
    client = make_client()
    assert client.get("/.env").status_code == 404
    assert client.get("/").status_code == 403  # the in-memory ban holds
    assert "could not persist permaban" in caplog.text


def test_honeypot_ban_survives_restart():
    client = make_client()
    client.get("/.env")
    # simulate a server restart: in-memory state gone, database intact
    security._permabanned.clear()
    security._permabans_loaded = False
    fresh_client = make_client()
    assert fresh_client.get("/").status_code == 403


def test_lift_permaban_restores_access():
    client = make_client()
    client.get("/.env")
    assert client.get("/").status_code == 403
    # what the admin unban endpoint does: drop the row + the memory mirror
    with SessionLocal() as db:
        db.query(BannedIP).filter(BannedIP.ip == "testclient").delete()
        db.commit()
    security.lift_permaban("testclient")
    assert client.get("/").status_code == 200


def test_honeypot_prefix_instant_ban():
    client = make_client()
    assert client.get("/wp-admin/setup-config.php").status_code == 404
    assert client.get("/").status_code == 403


def test_robots_txt_advertises_the_bait():
    client = make_client()
    r = client.get("/robots.txt")
    assert r.status_code == 200
    assert "/internal/" in r.text
    # a scanner following the bait gets banned
    client.get("/internal/secrets")
    assert client.get("/").status_code == 403


def test_default_admin_path_is_not_a_trap():
    client = make_client()
    client.get("/admin")  # 404 here (no admin router in the mini app), but no ban
    assert client.get("/").status_code == 200


def test_renamed_admin_turns_default_path_into_honeypot(monkeypatch):
    monkeypatch.setattr(settings, "admin_path", "/panel-x7k2")
    client = make_client()
    assert client.get("/admin/users").status_code == 404
    assert client.get("/").status_code == 403


def test_renamed_admin_turns_default_login_page_into_honeypot(monkeypatch):
    """The login page lives under ADMIN_PATH too: probing the default
    /admin/login after a rename is a scanner, not the admin."""
    monkeypatch.setattr(settings, "admin_path", "/panel-x7k2")
    client = make_client()
    assert client.get("/admin/login").status_code == 404
    assert client.get("/").status_code == 403


def test_auth_requests_throttled_per_ip():
    client = make_client()
    codes = [client.post("/auth/login").status_code for _ in range(7)]
    assert codes == [200] * 5 + [429] * 2
    # throttled, not banned
    assert client.get("/").status_code == 200


def test_register_throttled_per_hour():
    client = make_client()
    codes = [client.post("/auth/register").status_code for _ in range(5)]
    assert codes == [200, 200, 200, 429, 429]


# --- per-account login backoff ----------------------------------------------


def test_login_backoff_per_account_and_ip():
    for _ in range(3):
        check_password_attempt_allowed("alice", "1.2.3.4")
    with pytest.raises(HTTPException) as exc:
        check_password_attempt_allowed("alice", "1.2.3.4")
    assert exc.value.status_code == 429
    assert "Retry-After" in exc.value.headers
    # same account from the owner's own IP is unaffected
    check_password_attempt_allowed("alice", "5.6.7.8")
    # other accounts from the attacker's IP are unaffected
    check_password_attempt_allowed("bob", "1.2.3.4")


def _spend_account_budget(subject: str, reserve) -> None:
    """One attempt per address until the account-wide budget is spent."""
    for n in range(site_settings.current().login_backoff_account_threshold):
        assert reserve(subject, f"192.0.2.{n + 1}")


def test_account_wide_budget_never_refuses_a_password_step():
    """Regression: a griefer spending the account-wide budget from many addresses
    used to refuse the owner's right password from every other address too. A
    password step from a fresh address is still admitted once it is spent."""
    subject = f"spread-{uuid.uuid4()}"
    try:
        _spend_account_budget(subject, reserve_password_attempt)
        assert reserve_password_attempt(subject, "203.0.113.200")
    finally:
        security.reset_login_backoff(subject)


def test_account_wide_budget_still_refuses_a_guess_at_a_proven_secret():
    """change_password and the admin code step keep the account-wide refusal: a
    stranger's guesses must not keep the owner from changing the password."""
    subject = f"guessed-{uuid.uuid4()}"
    try:
        _spend_account_budget(subject, reserve_guess)
        assert not reserve_guess(subject, "203.0.113.200")
        with pytest.raises(HTTPException) as exc:
            check_guess_allowed(subject, "203.0.113.200")
        assert exc.value.status_code == 429
    finally:
        security.reset_login_backoff(subject)


class _FakeSession:
    """Stands in for the request's session: counts the rollbacks before a wait."""

    def __init__(self):
        self.rollbacks = 0

    def rollback(self) -> None:
        self.rollbacks += 1


def test_wrong_password_over_the_account_budget_waits_once(monkeypatch):
    """Over the account-wide budget a wrong password is slowed by the penalty, not
    refused; a wrong password under it is answered at once."""
    waits: list[float] = []
    monkeypatch.setattr(security, "time", SimpleNamespace(time=time.time, sleep=waits.append))
    subject = f"slowed-{uuid.uuid4()}"
    db = _FakeSession()
    try:
        note_login_failure(subject, db)
        assert waits == []
        _spend_account_budget(subject, reserve_password_attempt)
        note_login_failure(subject, db)
        assert waits == [security._ACCOUNT_CEILING_PENALTY_SECONDS]
        assert db.rollbacks == 1  # the connection went back before the wait
    finally:
        security.reset_login_backoff(subject)


def test_wrong_password_waits_nothing_while_the_guard_is_disabled(monkeypatch):
    waits: list[float] = []
    monkeypatch.setattr(security, "time", SimpleNamespace(time=time.time, sleep=waits.append))
    monkeypatch.setattr(settings, "abuse_guard_enabled", False)
    note_login_failure(f"off-{uuid.uuid4()}", _FakeSession())
    assert waits == []


def _wait_until_parked(entered: list[float], count: int) -> None:
    deadline = time.monotonic() + PATIENCE_S
    while len(entered) < count and time.monotonic() < deadline:
        time.sleep(0.01)


def test_penalty_waits_are_capped_and_past_the_cap_the_answer_is_not_delayed(monkeypatch):
    """Regression: every slowed wrong password parked a server thread. Past
    _MAX_PENALTY_WAITS waits at once, the next answers without waiting, and a
    finished wait gives its place back."""
    entered: list[float] = []
    release = threading.Event()

    def parked_sleep(seconds: float) -> None:
        entered.append(seconds)
        release.wait(PATIENCE_S)

    monkeypatch.setattr(security, "time", SimpleNamespace(time=time.time, sleep=parked_sleep))
    subject = f"capped-{uuid.uuid4()}"
    db = _FakeSession()
    _spend_account_budget(subject, reserve_password_attempt)
    waiters = [
        threading.Thread(target=note_login_failure, args=(subject, db)) for _ in range(security._MAX_PENALTY_WAITS)
    ]
    try:
        for waiter in waiters:
            waiter.start()
        _wait_until_parked(entered, security._MAX_PENALTY_WAITS)
        note_login_failure(subject, db)  # past the cap: returns at once, no wait
        assert len(entered) == security._MAX_PENALTY_WAITS
        release.set()
        for waiter in waiters:
            waiter.join(PATIENCE_S)
        note_login_failure(subject, db)  # the places came back: this one waits again
        assert len(entered) == security._MAX_PENALTY_WAITS + 1
    finally:
        release.set()
        security.reset_login_backoff(subject)


def test_admin_bans_page_and_unban(client, admin_enabled):
    with SessionLocal() as db:
        ban = BannedIP(ip="203.0.113.7", reason="honeypot hit: /.env")
        db.add(ban)
        db.commit()
        ban_id = ban.id
    security._permabanned.add("203.0.113.7")

    page = client.get("/admin/bans", headers=admin_enabled)
    assert page.status_code == 200
    assert "203.0.113.7" in page.text

    r = client.post(f"/admin/bans/{ban_id}/delete", headers=admin_enabled, follow_redirects=False)
    assert r.status_code == 303
    assert "203.0.113.7" not in security._permabanned
    with SessionLocal() as db:
        assert db.query(BannedIP).count() == 0


def test_simultaneous_attempts_never_pass_the_budget():
    """Regression: the budget was checked, bcrypt ran, and only then was the
    failure counted, so thirty requests arriving together from one address all
    saw room and all got a password check. The attempt is now counted in the same
    critical section as the check: exactly the budget is admitted."""
    budget = site_settings.current().login_backoff_threshold
    subject = f"racer-{uuid.uuid4()}"
    barrier = threading.Barrier(30)

    def attempt(_):
        barrier.wait()
        return security.reserve_password_attempt(subject, "192.0.2.50")

    try:
        with ThreadPoolExecutor(max_workers=30) as pool:
            admitted = sum(pool.map(attempt, range(30)))
    finally:
        security.reset_login_backoff(subject)
    assert admitted == budget


def test_refused_attempts_count_nothing_and_success_refunds_the_budget():
    """A refused attempt must not extend the window, and a success clears what
    was counted, so the owner's next wrong guesses start from zero."""
    ss = site_settings.current()
    subject = f"refund-{uuid.uuid4()}"
    try:
        for _ in range(ss.login_backoff_threshold):
            assert security.reserve_password_attempt(subject, "192.0.2.51")
        assert not security.reserve_password_attempt(subject, "192.0.2.51")
        assert not security.reserve_password_attempt(subject, "192.0.2.51")
        security.note_login_success(subject, "192.0.2.51")
        assert security.reserve_password_attempt(subject, "192.0.2.51")
    finally:
        security.reset_login_backoff(subject)


def test_login_backoff_case_insensitive():
    for _ in range(3):
        check_password_attempt_allowed("Alice", "1.2.3.4")
    with pytest.raises(HTTPException):
        check_password_attempt_allowed("alice", "1.2.3.4")


# --- origin check (CSRF defense-in-depth) ------------------------------------


def make_origin_client() -> TestClient:
    app = FastAPI()
    app.add_middleware(OriginCheckMiddleware)

    @app.get("/things")
    def read():
        return {"ok": True}

    @app.post("/things")
    def create():
        return {"ok": True}

    return TestClient(app)


def test_post_without_origin_passes():
    """Non-browser clients (the app, curl) send no Origin header at all."""
    assert make_origin_client().post("/things").status_code == 200


def test_same_origin_post_passes():
    """The admin panel's own <form method=post> buttons."""
    r = make_origin_client().post("/things", headers={"Origin": "http://testserver"})
    assert r.status_code == 200


def test_allowlisted_origin_post_passes():
    r = make_origin_client().post("/things", headers={"Origin": settings.cors_origins[0]})
    assert r.status_code == 200


def test_foreign_origin_post_rejected():
    r = make_origin_client().post("/things", headers={"Origin": "https://evil.example"})
    assert r.status_code == 403
    assert r.json()["detail"] == "Origin not allowed"


def test_null_origin_post_rejected():
    """`Origin: null` is what sandboxed iframes and opaque contexts send."""
    r = make_origin_client().post("/things", headers={"Origin": "null"})
    assert r.status_code == 403


def make_admin_origin_client() -> TestClient:
    app = FastAPI()
    app.add_middleware(OriginCheckMiddleware)

    @app.post(f"{settings.admin_path}/things")
    def create():
        return {"ok": True}

    @app.post(f"{settings.admin_path}things")  # a sibling path that merely shares the prefix
    def sibling():
        return {"ok": True}

    return TestClient(app)


def test_admin_post_rejects_allowlisted_origin():
    """The admin session is a cookie, and SameSite treats every *.renar.app
    host as one site, so the web app's (CORS-allowlisted) origin must not be
    able to post to the panel."""
    r = make_admin_origin_client().post(f"{settings.admin_path}/things", headers={"Origin": settings.cors_origins[0]})
    assert r.status_code == 403


def test_admin_path_with_a_trailing_slash_rejects_allowlisted_origin(monkeypatch):
    """ADMIN_PATH=/x/ serves the panel at /x/...: just as protected."""
    client = make_admin_origin_client()
    path = f"{settings.admin_path}/things"
    monkeypatch.setattr(settings, "admin_path", f"{settings.admin_path}/")
    assert client.post(path, headers={"Origin": settings.cors_origins[0]}).status_code == 403
    assert client.post(path, headers={"Origin": "http://testserver"}).status_code == 200


def test_sibling_of_the_admin_path_gets_the_strict_csp():
    r = make_headers_client().get(f"{settings.admin_path}things")
    assert r.headers["Content-Security-Policy"].startswith("default-src 'none'")


def test_admin_path_of_only_a_slash_is_the_default(monkeypatch):
    """The panel falls back to /admin then, so /admin is no trap."""
    monkeypatch.setattr(settings, "admin_path", "/")
    assert security.is_admin_path("/admin/users")
    assert not security._is_honeypot("/admin/users")


def test_admin_post_accepts_own_origin():
    r = make_admin_origin_client().post(f"{settings.admin_path}/things", headers={"Origin": "http://testserver"})
    assert r.status_code == 200


def test_admin_prefix_sibling_path_keeps_cors_allowlist():
    r = make_admin_origin_client().post(f"{settings.admin_path}things", headers={"Origin": settings.cors_origins[0]})
    assert r.status_code == 200


def test_foreign_origin_get_passes():
    """Safe methods are never blocked (CORS handles read protection)."""
    r = make_origin_client().get("/things", headers={"Origin": "https://evil.example"})
    assert r.status_code == 200


# --- security headers ---------------------------------------------------------


def make_headers_client() -> TestClient:
    app = FastAPI()
    app.add_middleware(SecurityHeadersMiddleware)

    @app.get("/admin/users")
    def admin_page():
        return {"ok": True}

    @app.get("/admin/secret")
    def admin_no_store():
        return JSONResponse({"ok": True}, headers={"Cache-Control": "no-store"})

    @app.get("/admin/raw")
    def admin_no_transform():
        return JSONResponse({"ok": True}, headers={"Cache-Control": "private, no-transform"})

    @app.get("/titles")
    def api_route():
        return {"ok": True}

    @app.get("/auth/turnstile-widget/{session_id}")
    def turnstile_widget(session_id: str):
        return {"ok": True}

    @app.get("/auth/account-deletion")
    def deletion_page():
        return {"ok": True}

    return TestClient(app)


def test_admin_referrer_policy_preserves_origin_header():
    """Must NOT be `no-referrer`: per the Fetch spec the Origin header follows
    the referrer policy on non-CORS POSTs, so `no-referrer` makes browsers
    send `Origin: null` on the panel's own form buttons and OriginCheck
    rejects them (regression: every admin POST answered 403)."""
    r = make_headers_client().get("/admin/users")
    assert r.headers["Referrer-Policy"] == "same-origin"


def test_admin_pages_forbid_proxy_rewrites():
    """Regression: Cloudflare's Email Address Obfuscation turned addresses
    into "[email protected]", decoded only on page load, so the Refresh
    button's swapped-in table showed the placeholder. `no-transform` turns
    it off; an existing Cache-Control value is kept."""
    client = make_headers_client()
    assert client.get("/admin/users").headers["Cache-Control"] == "no-transform"
    assert client.get("/admin/secret").headers["Cache-Control"] == "no-store, no-transform"
    assert client.get("/admin/raw").headers["Cache-Control"] == "private, no-transform"
    assert "Cache-Control" not in client.get("/titles").headers


def test_account_deletion_page_referrer_policy_preserves_origin_header():
    """Regression: under `no-referrer` the deletion form's POST carried
    `Origin: null` (Fetch spec), which OriginCheck refuses with 403."""
    r = make_headers_client().get("/auth/account-deletion")
    assert r.headers["Referrer-Policy"] == "same-origin"


def test_api_routes_send_no_referrer():
    r = make_headers_client().get("/titles")
    assert r.headers["Referrer-Policy"] == "no-referrer"
    assert r.headers["Content-Security-Policy"].startswith("default-src 'none'")


def test_only_the_api_root_may_load_its_own_images():
    """The root's CSP lets the browser load the same-origin favicon (Firefox
    applies the page CSP to the tab icon); every other API reply still
    allows nothing at all."""
    client = make_headers_client()
    assert client.get("/").headers["Content-Security-Policy"] == (
        "default-src 'none'; img-src 'self'; frame-ancestors 'none'"
    )
    assert client.get("/titles").headers["Content-Security-Policy"] == "default-src 'none'; frame-ancestors 'none'"


def test_turnstile_widget_csp_allows_cloudflare_script():
    """Regression: the blanket `default-src 'none'` on every non-admin route
    silently blocked the widget page's own inline <script> and Cloudflare's
    https://challenges.cloudflare.com/turnstile/v0/api.js — the checkbox
    never rendered (blank page), independent of any domain-allowlist issue
    on the Cloudflare dashboard side."""
    r = make_headers_client().get("/auth/turnstile-widget/some-session")
    csp = r.headers["Content-Security-Policy"]
    assert "https://challenges.cloudflare.com" in csp
    assert "'unsafe-inline'" in csp


def test_only_the_turnstile_widget_may_be_framed():
    """The app shows the widget page inside its sign-up screen; framing any other page is refused."""
    client = make_headers_client()
    widget = client.get("/auth/turnstile-widget/some-session")
    assert "X-Frame-Options" not in widget.headers
    assert widget.headers["Content-Security-Policy"].endswith("frame-ancestors *")
    for path in ("/", "/titles"):
        other = client.get(path)
        assert other.headers["X-Frame-Options"] == "DENY"
        assert other.headers["Content-Security-Policy"].endswith("frame-ancestors 'none'")


# ---------------------------------------------------------------------------
# Unit tests — pure / low-level security helpers
# ---------------------------------------------------------------------------


def test_prune_removes_stale_entries():
    """_prune discards deque entries older than the cutoff (line 332)."""
    import time
    from collections import deque

    from renar_backend.users.security import _prune

    dq = deque([1.0, 2.0, 3.0, time.time()])
    _prune(dq, time.time() - 0.1)  # cutoff 100ms ago — only the recent entry survives
    assert len(dq) == 1


def test_reset_login_backoff_clears_all_tracked_failures():
    """reset_login_backoff removes failures across every IP for the account (lines 318-322)."""
    from renar_backend.users.security import reset_login_backoff

    for ip in ("1.2.3.4", "5.6.7.8", "9.9.9.9"):
        check_password_attempt_allowed("charlie", ip)
    reset_login_backoff("charlie")
    # All IPs cleared — no 429 should be raised for charlie
    check_password_attempt_allowed("charlie", "1.2.3.4")
    check_password_attempt_allowed("charlie", "5.6.7.8")
    check_password_attempt_allowed("charlie", "9.9.9.9")


def test_client_ip_reads_x_forwarded_for_when_trust_proxy_enabled():
    """client_ip returns the rightmost X-Forwarded-For hop when trust_proxy_headers=True
    (lines 337-341)."""
    from renar_backend import site_settings as _ss
    from renar_backend.database import SessionLocal
    from renar_backend.users.security import client_ip

    db = SessionLocal()
    try:
        from renar_backend.site_settings import get_site_settings

        ss = get_site_settings(db)
        ss.trust_proxy_headers = True
        db.commit()
    finally:
        db.close()
    _ss.current()  # reload: snapshot() only reads what is cached

    class _FakeHeaders(dict):
        def get(self, key, default=None):
            return super().get(key, default)

    class _FakeRequest:
        headers = _FakeHeaders({"x-forwarded-for": "203.0.113.1, 10.0.0.1"})
        client = type("c", (), {"host": "172.64.0.10"})()  # a Cloudflare proxy: must not be returned

    assert client_ip(_FakeRequest()) == "10.0.0.1"


def _request_from(peer: str, forwarded: str | None):
    """A request whose socket peer is `peer`, carrying `forwarded` as X-Forwarded-For."""
    headers = {} if forwarded is None else {"x-forwarded-for": forwarded}
    return type("R", (), {"headers": headers, "client": type("c", (), {"host": peer})()})()


@pytest.fixture
def proxy_headers_trusted():
    from renar_backend import site_settings as _ss
    from renar_backend.database import SessionLocal
    from renar_backend.site_settings import get_site_settings

    with SessionLocal() as db:
        get_site_settings(db).trust_proxy_headers = True
        db.commit()
    _ss.current()


@pytest.mark.parametrize("forged", ["127.0.0.1", "198.51.100.7, 127.0.0.1"])
def test_a_client_reaching_the_origin_directly_cant_choose_its_address(proxy_headers_trusted, forged):
    """The legacy :8882 port reaches the origin without Cloudflare: a header
    written there must not pass for an exempt address or frame a victim."""
    from renar_backend.users.security import client_ip

    assert client_ip(_request_from("203.0.113.9", forged)) == "203.0.113.9"


def test_a_forwarded_address_is_read_in_its_canonical_form(proxy_headers_trusted):
    """Regression: bans and exempt addresses are stored canonical, so an address
    written another way (upper case, zeros) missed them."""
    from renar_backend.users.security import client_ip

    assert client_ip(_request_from("127.0.0.1", "2001:DB8:0:0::1")) == "2001:db8::1"


@pytest.mark.parametrize("proxy", ["127.0.0.1", "::1", "2606:4700::6810:84e5", "::ffff:104.16.1.1"])
def test_a_local_proxy_or_cloudflare_passes_the_callers_address_on(proxy_headers_trusted, proxy):
    from renar_backend.users.security import client_ip

    assert client_ip(_request_from(proxy, "198.51.100.7")) == "198.51.100.7"


@pytest.mark.parametrize("forwarded", ["not-an-address", "1.2.3.4.5", "203.0.113.1,", "9" * 200])
def test_a_forwarded_entry_that_is_not_an_address_falls_back_to_the_proxy(proxy_headers_trusted, forwarded, caplog):
    """Regression: the rightmost entry used to be returned unchecked, so a garbage
    or oversize value became the client's address (and its ban or exemption key).
    An entry that isn't an IP address now falls back to the trusted proxy."""
    from renar_backend.users.security import client_ip

    with caplog.at_level("WARNING", logger="renar_backend.users.security"):
        assert client_ip(_request_from("172.64.0.10", forwarded)) == "172.64.0.10"
    assert "is not an IP address" in caplog.text


def test_a_valid_ipv6_forwarded_entry_is_returned_canonical(proxy_headers_trusted):
    from renar_backend.users.security import client_ip

    assert client_ip(_request_from("172.64.0.10", "203.0.113.5, 2001:DB8::1")) == "2001:db8::1"


@pytest.fixture
def fresh_warnings(monkeypatch):
    from renar_backend.users import proxy_networks

    monkeypatch.setattr(proxy_networks, "_warned_peers", set())
    return proxy_networks


def test_an_untrusted_peer_sending_forwarded_for_is_warned_about_once(proxy_headers_trusted, fresh_warnings, caplog):
    """A peer outside the proxy ranges is ignored, and the operator is told once
    (the list may be stale), not on every request."""
    from renar_backend.users.security import client_ip

    with caplog.at_level("WARNING", logger="renar_backend.users.proxy_networks"):
        for _ in range(3):
            assert client_ip(_request_from("198.51.100.44", "203.0.113.1")) == "198.51.100.44"
    warnings = [record for record in caplog.records if record.levelname == "WARNING"]
    assert len(warnings) == 1
    assert "198.51.100.44" in warnings[0].getMessage()
    assert "https://www.cloudflare.com/ips-v4" in warnings[0].getMessage()


def test_the_untrusted_peer_warning_is_bounded(proxy_headers_trusted, fresh_warnings, monkeypatch, caplog):
    from renar_backend.users.security import client_ip

    monkeypatch.setattr(fresh_warnings, "_WARNED_PEERS_LIMIT", 2)
    with caplog.at_level("WARNING", logger="renar_backend.users.proxy_networks"):
        for n in range(5):
            client_ip(_request_from(f"198.51.100.{100 + n}", "203.0.113.1"))
    assert len(fresh_warnings._warned_peers) == 2
    assert sum(record.levelname == "WARNING" for record in caplog.records) == 2


def test_a_peer_that_is_not_an_address_is_not_warned_about(proxy_headers_trusted, fresh_warnings, caplog):
    """'testclient' and 'unknown' are test clients or missing sockets, not
    addresses to warn about on every test run."""
    from renar_backend.users.security import client_ip

    with caplog.at_level("WARNING", logger="renar_backend.users.proxy_networks"):
        assert client_ip(_request_from("testclient", "203.0.113.1")) == "testclient"
    assert not [record for record in caplog.records if record.levelname == "WARNING"]


def test_a_peer_that_isnt_an_address_is_never_a_proxy():
    from renar_backend.users.proxy_networks import is_trusted_proxy

    assert not is_trusted_proxy("unknown")
    assert not is_trusted_proxy("testclient")


def test_client_ip_falls_back_to_client_host_when_no_forwarded_header():
    """When trust_proxy_headers=True but X-Forwarded-For is absent, fall back to client.host."""
    from renar_backend import site_settings as _ss
    from renar_backend.database import SessionLocal
    from renar_backend.users.security import client_ip

    db = SessionLocal()
    try:
        from renar_backend.site_settings import get_site_settings

        ss = get_site_settings(db)
        ss.trust_proxy_headers = True
        db.commit()
    finally:
        db.close()
    _ss.current()

    class _FakeHeaders(dict):
        def get(self, key, default=None):
            return super().get(key, default)

    class _FakeRequest:
        headers = _FakeHeaders({})  # no x-forwarded-for
        client = type("c", (), {"host": "192.168.0.1"})()

    assert client_ip(_FakeRequest()) == "192.168.0.1"


# ---------------------------------------------------------------------------
# DB-exception paths — monkeypatch SessionLocal to raise
# ---------------------------------------------------------------------------


def test_load_permabans_db_exception_is_swallowed(monkeypatch):
    """_load_permabans catches any DB error and logs it (lines 124-125)."""
    from renar_backend.users import security

    monkeypatch.setattr(security, "SessionLocal", lambda: (_ for _ in ()).throw(RuntimeError("db down")))
    security._permabans_loaded = False
    security._load_permabans()  # must not raise
    assert not security._permabans_loaded  # stays False on error


def test_permaban_db_exception_still_adds_to_memory_but_raises(monkeypatch):
    """permaban adds to the in-memory set (effective immediately, line 129)
    even when the DB write fails — but the DB failure itself now propagates
    rather than being silently swallowed (see the fuzz-discovered "no silent
    failure" fix: a caller like POST /svc/bans must be able to tell a ban
    didn't actually persist, instead of always getting back {"status": "ok"})."""
    from renar_backend.users import security

    monkeypatch.setattr(security, "SessionLocal", lambda: (_ for _ in ()).throw(RuntimeError("db down")))
    security._permabanned.discard("9.8.7.6")
    with pytest.raises(RuntimeError, match="db down"):
        security.permaban("9.8.7.6", "test")
    assert "9.8.7.6" in security._permabanned  # memory set updated despite DB error


def test_permaban_duplicate_handles_integrity_error():
    """A second permaban call for the same IP hits the unique index on
    banned_ips.ip: that duplicate is logged and taken as done."""
    from renar_backend.users import security

    security.permaban("10.0.0.200", "first hit")
    security.permaban("10.0.0.200", "second hit")  # must not raise
    assert "10.0.0.200" in security._permabanned


def test_permaban_failing_on_anything_but_the_duplicate_raises(monkeypatch):
    from sqlalchemy.exc import IntegrityError

    from renar_backend.users import security

    security.permaban("203.0.113.201", "first hit")
    monkeypatch.setattr(security, "is_unique_violation", lambda exc, name: False)
    with pytest.raises(IntegrityError):
        security.permaban("203.0.113.201", "second hit")


def test_strike_and_maybe_ban_db_exception_returns_fallback(monkeypatch):
    """When the DB is unreachable, strike_and_maybe_ban returns a safe fallback
    (1 strike, short ban) instead of propagating (lines 210-212)."""
    from renar_backend.users import security

    monkeypatch.setattr(security, "SessionLocal", lambda: (_ for _ in ()).throw(RuntimeError("db down")))
    count, until = security.strike_and_maybe_ban("1.2.3.99", "test")
    assert count == 1
    assert until is not None and until > 0


def test_load_active_temp_bans_db_exception_returns_empty(monkeypatch):
    """load_active_temp_bans logs and returns {} when DB is unreachable (lines 231-232)."""
    from renar_backend.users import security

    monkeypatch.setattr(security, "SessionLocal", lambda: (_ for _ in ()).throw(RuntimeError("db down")))
    result = security.load_active_temp_bans()
    assert result == {}


# ---------------------------------------------------------------------------
# load_active_temp_bans — datetime and expiry branches
# ---------------------------------------------------------------------------


def test_load_active_temp_bans_with_naive_datetime(monkeypatch):
    """When the DB driver returns a timezone-naive banned_until, the code attaches
    UTC tzinfo before comparing (line 228). Monkeypatch the query so the test
    doesn't depend on the driver's own timezone handling."""
    from datetime import UTC, datetime, timedelta

    from renar_backend.users import security
    from renar_backend.users.security import load_active_temp_bans

    naive_future = datetime.now(UTC).replace(tzinfo=None) + timedelta(hours=1)

    class _FakeQuery:
        def filter(self, *a, **kw):
            return self

        def all(self):
            return [("203.0.113.50", naive_future)]

    class _FakeDB:
        def query(self, *a):
            return _FakeQuery()

        def __enter__(self):
            return self

        def __exit__(self, *a):
            pass

    monkeypatch.setattr(security, "SessionLocal", lambda: _FakeDB())
    result = load_active_temp_bans()
    assert "203.0.113.50" in result


def test_load_active_temp_bans_excludes_already_expired():
    """A Strike whose banned_until is in the past must NOT appear in the result
    (the False branch of `if banned_until > now_dt:`, line 229->226)."""
    from datetime import UTC, datetime, timedelta

    from renar_backend.database import SessionLocal
    from renar_backend.models import Strike
    from renar_backend.users.security import load_active_temp_bans

    past = datetime.now(UTC) - timedelta(hours=2)
    with SessionLocal() as db:
        db.add(Strike(ip="203.0.113.51", count=1, reason="test", last_offense_at=datetime.now(UTC), banned_until=past))
        db.commit()

    result = load_active_temp_bans()
    assert "203.0.113.51" not in result


# ---------------------------------------------------------------------------
# _cleanup_old_strikes — enabled/disabled/exception branches
# ---------------------------------------------------------------------------


def test_cleanup_old_strikes_when_disabled(monkeypatch):
    """When the strike_cleanup task is disabled, _cleanup_old_strikes returns
    immediately without touching the DB (line 241)."""
    from renar_backend import task_runs
    from renar_backend.users import security

    monkeypatch.setattr(task_runs, "is_enabled", lambda key: False)
    security._last_strike_cleanup = 0.0
    security._cleanup_old_strikes(0.0)  # must return early without DB access


def test_cleanup_old_strikes_waits_out_its_interval(monkeypatch):
    """A second clean-up within the interval leaves the old strikes; once it has passed, they go."""
    monkeypatch.setattr(security.task_runs, "get_interval_minutes", lambda key: 60)

    def strikes() -> int:
        with SessionLocal() as db:
            return db.query(Strike).count()

    first = time.time()
    security._cleanup_old_strikes(first)
    with SessionLocal() as db:
        db.add(Strike(ip="203.0.113.9", count=1, reason="flood", last_offense_at=utcnow() - timedelta(days=31)))
        db.commit()

    security._cleanup_old_strikes(first + 59 * 60)
    assert strikes() == 1
    security._cleanup_old_strikes(first + 60 * 60)
    assert strikes() == 0


def test_cleanup_old_strikes_db_exception_is_swallowed(monkeypatch):
    """A DB error during strike cleanup is logged and swallowed (lines 253-255)."""
    from renar_backend import task_runs
    from renar_backend.users import security

    monkeypatch.setattr(task_runs, "is_enabled", lambda key: True)
    monkeypatch.setattr(task_runs, "get_interval_minutes", lambda key: 0)  # interval = 0 → always runs
    security._last_strike_cleanup = 0.0
    monkeypatch.setattr(security, "SessionLocal", lambda: (_ for _ in ()).throw(RuntimeError("db down")))
    security._cleanup_old_strikes(security.time.time())  # must not raise


# ---------------------------------------------------------------------------
# Middleware instance-level tests — sweep and temp-ban loading
# ---------------------------------------------------------------------------


def test_sweep_removes_expired_temp_bans_from_dict():
    """_sweep deletes entries from banned_until whose `until` is in the past (line 409)."""
    import time
    from unittest.mock import MagicMock

    from renar_backend.users.security import AbuseGuardMiddleware

    mw = AbuseGuardMiddleware(MagicMock())
    mw.banned_until = {"expired.ip": time.time() - 100, "live.ip": time.time() + 3600}
    mw._sweep(time.time())
    assert "expired.ip" not in mw.banned_until
    assert "live.ip" in mw.banned_until


def test_sweep_prunes_oversized_tracker(monkeypatch):
    """When a tracker dict exceeds 10 000 entries, _sweep removes stale ones (lines 406-407)."""
    import time
    from unittest.mock import MagicMock

    from renar_backend import task_runs
    from renar_backend.users.security import AbuseGuardMiddleware

    # Prevent _cleanup_old_strikes from touching the DB during this test
    monkeypatch.setattr(task_runs, "is_enabled", lambda key: False)

    mw = AbuseGuardMiddleware(MagicMock())
    now = time.time()
    # Inject 10 001 stale hits (200 s old, well past the 60 s window)
    for i in range(10_001):
        mw.hits[f"10.{i // 65536}.{(i // 256) % 256}.{i % 256}"].append(now - 200)

    assert len(mw.hits) == 10_001
    mw._sweep(now)
    assert len(mw.hits) == 0


def test_active_temp_bans_loaded_on_first_dispatch():
    """On the first request through a fresh AbuseGuardMiddleware instance,
    active temp bans from the DB are loaded into banned_until (line 418)."""
    from datetime import UTC, datetime, timedelta

    from renar_backend.database import SessionLocal
    from renar_backend.models import Strike

    future = datetime.now(UTC) + timedelta(hours=1)
    with SessionLocal() as db:
        db.add(
            Strike(
                ip="testclient", count=1, reason="pre-existing", last_offense_at=datetime.now(UTC), banned_until=future
            )
        )
        db.commit()

    client = make_client()
    r = client.get("/")
    assert r.status_code == 429  # temp ban loaded from DB, request denied


def test_expired_temp_ban_is_cleared_on_next_request(monkeypatch):
    """When an IP's ban epoch has passed, dispatch removes it from banned_until
    and allows the request through (line 433)."""
    import time as _time_mod

    from renar_backend.users import security

    client = make_client()
    # Trigger a temp ban via flood
    for _ in range(41):
        client.get("/")
    assert client.get("/health").status_code == 429  # currently banned

    # Fast-forward time past every ban and rate-limit window
    far_future = _time_mod.time() + 90_000  # 25 hours ahead
    monkeypatch.setattr(security.time, "time", lambda: far_future)
    r = client.get("/health")
    # Ban expired → request goes through (health is always uncounted)
    assert r.status_code == 200


# ---------------------------------------------------------------------------
# Middleware — flood escalates to permaban at strike threshold
# ---------------------------------------------------------------------------


def test_flood_ban_escalates_to_permaban_at_threshold():
    """When the offense count reaches strike_ban_threshold, _ban calls permaban
    instead of setting a temp ban (lines 388-390)."""
    from renar_backend import site_settings as _ss
    from renar_backend.database import SessionLocal
    from renar_backend.users import security

    db = SessionLocal()
    try:
        from renar_backend.site_settings import get_site_settings

        ss = get_site_settings(db)
        ss.strike_ban_threshold = 1  # first offense = permaban
        db.commit()
    finally:
        db.close()
    _ss._cache_ts = 0.0  # invalidate cache

    client = make_client()
    # Trigger flood ban (> 40 req/min per guard_settings)
    for _ in range(41):
        client.get("/")

    # After the first ban, count=1 >= threshold=1 → permabanned, not temp-banned
    r = client.get("/")
    assert r.status_code == 403  # permanent ban

    # Confirm in-memory mirror was updated
    assert "testclient" in security._permabanned


# --- favicon ---------------------------------------------------------------


def test_favicon_served(client):
    """The real app serves a multi-size ICO, cacheable for a day."""
    import io

    from PIL import Image

    r = client.get("/favicon.ico")
    assert r.status_code == 200
    assert r.headers["content-type"] == "image/x-icon"
    assert "max-age=86400" in r.headers["cache-control"]
    assert Image.open(io.BytesIO(r.content)).info["sizes"] == {(16, 16), (32, 32), (48, 48), (64, 64)}


def test_favicon_is_the_dark_renar_tile(client):
    """Not just any icon: a dark tile (#17191a) with the light mark on it."""
    import io

    from PIL import Image

    icon = Image.open(io.BytesIO(client.get("/favicon.ico").content))
    icon.size = (64, 64)
    raw = icon.convert("RGBA").tobytes()
    pixels = [tuple(raw[i : i + 4]) for i in range(0, len(raw), 4)]
    opaque = [p[:3] for p in pixels if p[3] == 255]
    assert sum(1 for p in opaque if max(abs(p[0] - 0x17), abs(p[1] - 0x19), abs(p[2] - 0x1A)) <= 6) > len(opaque) // 2
    assert any(min(p) > 200 for p in opaque)  # the light spiral


def test_favicon_not_in_openapi_schema():
    from renar_backend.main import app

    paths = app.openapi()["paths"]
    assert "/health" in paths
    assert "/favicon.ico" not in paths


def test_favicon_never_counts_as_probe():
    """A browser re-fetching the icon far past the probe threshold never
    gets the client banned."""
    client = make_client()
    for _ in range(settings.probe_ban_threshold + 5):
        assert client.get("/favicon.ico").status_code == 200
    assert client.get("/").status_code == 200


def test_favicon_not_rate_limited(monkeypatch):
    """Icon fetches don't eat into the per-minute budget: ten of them at a
    limit of 3 all succeed, and the budget is still whole afterwards."""
    monkeypatch.setattr(settings, "rate_limit_per_minute", 3)
    client = make_client()
    assert [client.get("/favicon.ico").status_code for _ in range(10)] == [200] * 10
    assert [client.get("/").status_code for _ in range(3)] == [200] * 3
    assert client.get("/").status_code == 429


def test_missing_favicon_file_fails_at_import(tmp_path, monkeypatch):
    """A packaging bug (static/ not shipped) stops the app at import with
    the path in the error, instead of serving a broken icon."""
    import importlib

    from renar_backend.routers.admin import _html

    real_read_text = Path.read_text

    def missing(self, *args, **kwargs):
        if self.name == "renar-mark-dark.svg":
            raise FileNotFoundError(str(self))
        return real_read_text(self, *args, **kwargs)

    monkeypatch.setattr(Path, "read_text", missing)
    try:
        with pytest.raises(FileNotFoundError, match="renar-mark-dark.svg"):
            importlib.reload(_html)
    finally:
        monkeypatch.undo()
        importlib.reload(_html)


# --- bans that must persist, and ones that must not happen -------------------


@pytest.mark.parametrize("tail", ["x" * 400, "a%00b"])
def test_honeypot_ban_persists_whatever_the_path(tail):
    assert make_client().get(f"/wp-admin/{tail}").status_code == 404
    with SessionLocal() as db:
        assert db.query(BannedIP).filter(BannedIP.ip == "testclient").count() == 1


def test_probe_strike_escalates_whatever_the_path():
    from renar_backend.models import Strike

    client = make_client()
    for n in range(4):
        client.get(f"/{n}{'x' * 400}")
    with SessionLocal() as db:
        assert db.query(Strike).filter(Strike.ip == "testclient").one().count == 1


def test_honeypot_embedded_by_another_site_is_404_without_a_ban():
    client = make_client()
    r = client.get("/.env", headers={"Sec-Fetch-Site": "cross-site"})
    assert (r.status_code, r.json()) == (404, {"detail": "Not Found"})
    assert client.get("/").status_code == 200
    assert "testclient" not in security._permabanned


def test_another_sites_page_cant_get_its_visitors_banned_by_repeating_a_trap():
    """An <img> per trap path on another site's page: none of those hits may add up to a ban."""
    client = make_client()
    threshold = site_settings.snapshot().probe_ban_threshold
    for n in range(threshold + 2):
        client.get(f"/.env?{n}", headers={"Sec-Fetch-Site": "cross-site"})
    assert client.get("/").status_code == 200


@pytest.mark.parametrize("site", ["none", "same-origin", "same-site"])
def test_honeypot_opened_any_other_way_still_bans(site):
    client = make_client()
    client.get("/.env", headers={"Sec-Fetch-Site": site})
    assert client.get("/").status_code == 403


@pytest.mark.parametrize("path", sorted(security._AUTH_PATHS - {"/auth/register"}))
def test_every_credential_endpoint_has_the_tight_budget(path):
    client = make_client()
    codes = [client.post(path).status_code for _ in range(6)]
    assert codes[-1] == 429


def test_guard_never_reads_the_database_on_the_event_loop(monkeypatch):
    import asyncio

    from renar_backend import site_settings, task_runs

    def _off_loop(function):
        def _checked(*args):
            with pytest.raises(RuntimeError):
                asyncio.get_running_loop()
            calls.append(function.__name__)
            return function(*args)

        return _checked

    calls = []
    for name in ("_load_permabans", "load_active_temp_bans", "_cleanup_old_strikes", "strike_and_maybe_ban"):
        monkeypatch.setattr(security, name, _off_loop(getattr(security, name)))
    monkeypatch.setattr(site_settings, "get_site_settings", _off_loop(site_settings.get_site_settings))
    monkeypatch.setattr(task_runs, "_load_state", _off_loop(task_runs._load_state))
    site_settings.invalidate()
    client = make_client()
    for _ in range(41):
        client.get("/")
    assert {"get_site_settings", "_load_permabans", "load_active_temp_bans", "strike_and_maybe_ban"} <= set(calls)
