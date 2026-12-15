#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/07 14:16:43.927740
Revised: 2026/12/14 03:53:03.724250

The admin sign-in's second step (routers/admin/login_code.py): an account
with an authenticator passes its password into a short ``code`` session that
opens only the code page; the code (or a recovery code) then opens the panel.
An account without one is sent to set it up instead, never asked for a code.
"""

import time
from types import SimpleNamespace
from urllib.parse import quote

import pytest
from _admin_account_helpers import enrol, recovery_codes, strikes
from conftest import PASSWORD

from renar_backend import site_settings
from renar_backend.config import settings
from renar_backend.database import SessionLocal, engine
from renar_backend.models import AdminAccount, Strike, User
from renar_backend.routers.admin import _html
from renar_backend.users import admin_login, admin_session, authenticator, request_limits, security

pytestmark = pytest.mark.regression


def _password_step(client, next_path: str | None = None):
    data = {"username": "ada", "password": PASSWORD}
    if next_path is not None:
        data["next"] = next_path
    return client.post("/admin/login", data=data, follow_redirects=False)


@pytest.fixture
def enrolled(client, ada, clock):
    """``ada`` with an authenticator, signed out; returns it."""
    totp = enrol(client, clock)[0]
    client.cookies.clear()
    clock.tick()
    return totp


def test_an_account_without_an_authenticator_is_never_asked_for_a_code(client, ada):
    r = _password_step(client)
    assert (r.status_code, r.headers["location"]) == (303, "/admin/enrol")
    assert client.get("/admin/login/code", follow_redirects=False).headers["location"] == "/admin/login"
    assert client.get("/admin/users", follow_redirects=False).status_code in {303, 307}


def test_the_password_step_asks_an_enrolled_account_for_its_code(client, enrolled):
    r = _password_step(client, next_path="/admin/users")
    assert (r.status_code, r.headers["location"]) == (303, f"/admin/login/code?next={quote('/admin/users', safe='')}")
    page = client.get(r.headers["location"])
    assert page.status_code == 200
    assert "Authenticator code" in page.text and "<strong>ada</strong>" in page.text
    assert 'name="code"' in page.text and "required" in page.text
    assert 'pattern="' not in page.text  # a recovery code (xxxx-xxxx-xxxx) must get through the browser too
    assert 'value="/admin/users"' in page.text


def test_a_code_session_opens_nothing_but_the_code_step(client, enrolled):
    _password_step(client)
    assert client.get("/admin/users", follow_redirects=False).status_code in {303, 307}
    assert client.get("/admin/enrol", follow_redirects=False).headers["location"] == "/admin/login"
    assert client.get("/admin/login", follow_redirects=False).headers["location"] == "/admin/login/code?next=%2Fadmin"


def test_reloading_the_password_page_at_the_code_step_keeps_the_asked_page(client, enrolled):
    _password_step(client, next_path="/admin/users")
    r = client.get("/admin/login?next=/admin/users", follow_redirects=False)
    assert (r.status_code, r.headers["location"]) == (303, f"/admin/login/code?next={quote('/admin/users', safe='')}")
    unsafe = client.get("/admin/login?next=//evil.example", follow_redirects=False)
    assert unsafe.headers["location"] == "/admin/login/code?next=%2Fadmin"


def test_the_right_code_opens_the_panel_at_the_asked_page(client, enrolled, clock):
    _password_step(client, next_path="/admin/users")
    r = client.post(
        "/admin/login/code", data={"code": enrolled.at(clock.now), "next": "/admin/users"}, follow_redirects=False
    )
    assert (r.status_code, r.headers["location"]) == (303, "/admin/users")
    assert client.get("/admin/users").status_code == 200


def test_a_wrong_code_is_refused_with_a_strike_and_the_step_stays_open(client, enrolled, clock):
    _password_step(client)
    r = client.post("/admin/login/code", data={"code": "000000"}, follow_redirects=False)
    assert r.status_code == 401
    assert "Wrong code." in r.text
    assert strikes() == 1
    retry = client.post("/admin/login/code", data={"code": enrolled.at(clock.now)}, follow_redirects=False)
    assert (retry.status_code, retry.headers["location"]) == (303, "/admin")


def test_a_wrong_code_counts_against_the_account_like_every_other_code_step(client, enrolled, monkeypatch):
    noted = []
    real = security.note_login_failure
    monkeypatch.setattr(security, "note_login_failure", lambda subject, db: noted.append(subject) or real(subject, db))
    _password_step(client)
    assert client.post("/admin/login/code", data={"code": "000000"}, follow_redirects=False).status_code == 401
    assert len(noted) == 1


def test_a_reused_code_is_refused_without_a_strike_or_a_guess(client, ada, enrolled, clock, monkeypatch):
    # a second sign-in within the same 30 s types the right code again: no IP ban for it
    monkeypatch.setattr(settings, "abuse_guard_enabled", True)
    security._login_failures_by_key.clear()
    security._login_failures_by_account.clear()
    try:
        code = enrolled.at(clock.now)
        _password_step(client)
        assert client.post("/admin/login/code", data={"code": code}, follow_redirects=False).status_code == 303
        client.cookies.clear()
        _password_step(client)
        for _ in range(6):  # past login_backoff_threshold: a reused code spends nothing
            r = client.post("/admin/login/code", data={"code": code}, follow_redirects=False)
            assert r.status_code == 401 and "That code was just used" in r.text
        assert strikes() == 0
        assert not security._login_failures_by_account.get(security.authenticator_code_subject(ada["id"]))
        clock.tick()
        retry = client.post("/admin/login/code", data={"code": enrolled.at(clock.now)}, follow_redirects=False)
        assert (retry.status_code, retry.headers["location"]) == (303, "/admin")
    finally:
        security._login_failures_by_key.clear()
        security._login_failures_by_account.clear()


def test_a_recovery_code_signs_in_and_shows_what_is_left(client, ada, clock):
    codes = enrol(client, clock)[1]
    client.cookies.clear()
    _password_step(client)
    r = client.post("/admin/login/code", data={"code": codes[0]}, follow_redirects=False)
    assert (r.status_code, r.headers["location"]) == (303, "/admin/security?used=1")
    assert len(recovery_codes(client.get("/admin/security").text)) in {0, len(codes) - 1}


def test_the_code_step_without_a_session_goes_back_to_the_password(client, ada):
    assert client.get("/admin/login/code", follow_redirects=False).headers["location"] == "/admin/login"
    r = client.post("/admin/login/code", data={"code": "123456"}, follow_redirects=False)
    assert (r.status_code, r.headers["location"]) == (303, "/admin/login")
    assert strikes() == 0


def test_a_full_session_cannot_be_used_as_a_code_session(client, enrolled, clock):
    _password_step(client)
    client.post("/admin/login/code", data={"code": enrolled.at(clock.now)}, follow_redirects=False)
    assert client.get("/admin/login/code", follow_redirects=False).headers["location"] == "/admin/login"


def test_the_code_session_expires_after_a_few_minutes(client, enrolled, ada):
    with SessionLocal() as db:
        account, user = db.get(AdminAccount, ada["id"]), db.get(User, ada["id"])
        stale = admin_session.issue_account_session(
            account,
            user,
            admin_session.SessionKind(stage=admin_session.STAGE_CODE),
            now=time.time() - admin_session.CODE_STEP_SECONDS - 5,
        )
    client.cookies.set(admin_session.COOKIE_NAME, stale, path="/admin")
    assert client.get("/admin/login/code", follow_redirects=False).headers["location"] == "/admin/login"


def test_the_code_step_refuses_an_account_banned_after_its_password(client, enrolled, clock, ada):
    _password_step(client)
    with SessionLocal() as db:
        db.get(User, ada["id"]).banned = True
        db.commit()
        assert admin_login.check_code(db, ada["id"], enrolled.at(clock.now)) is authenticator.CodeCheck.WRONG
    r = client.post("/admin/login/code", data={"code": enrolled.at(clock.now)}, follow_redirects=False)
    assert r.status_code == 303 and r.headers["location"] == "/admin/login"


def test_check_code_refuses_an_unknown_or_unenrolled_account(client, ada):
    with SessionLocal() as db:
        assert admin_login.check_code(db, 999999, "123456") is authenticator.CodeCheck.WRONG
        assert admin_login.check_code(db, ada["id"], "123456") is authenticator.CodeCheck.WRONG


def test_sign_in_as_someone_else_logs_out_to_the_password_form(client, enrolled):
    _password_step(client)
    page = client.get("/admin/login/code").text
    assert 'formaction="/admin/logout" formnovalidate' in page
    r = client.post("/admin/logout", follow_redirects=False)
    assert (r.status_code, r.headers["location"]) == (303, "/admin/login")
    form = client.get("/admin/login", follow_redirects=False)
    assert form.status_code == 200 and 'name="password"' in form.text


def test_each_wrong_code_escalates_the_ip_ban(client, enrolled, monkeypatch):
    # the abuse guard is off in tests (it is covered on its own): check the ban it is handed
    bans = []
    monkeypatch.setattr(security, "note_temp_ban", lambda ip, until: bans.append((ip, until)))
    _password_step(client)
    for code in ("000000", "111111"):
        assert client.post("/admin/login/code", data={"code": code}, follow_redirects=False).status_code == 401
    with SessionLocal() as db:
        assert db.query(Strike).one().count == 2
    assert [ip for ip, _ in bans] == ["testclient", "testclient"] and bans[1][1] > bans[0][1]


def test_a_code_session_is_not_signed_in_for_large_uploads(client, enrolled, monkeypatch):
    monkeypatch.setattr(request_limits, "MAX_BODY_BYTES", 2_000)
    _password_step(client)
    r = client.post(f"{_html._P}/app-releases", content=b"x" * 10_000)
    assert r.status_code == 413


class _Lowered:
    """The site settings with the per-account backoff after three failures."""

    def __init__(self, base):
        self._base = base

    def __getattr__(self, name):
        return 3 if name == "login_backoff_account_threshold" else getattr(self._base, name)


def test_wrong_codes_from_many_addresses_put_the_account_under_backoff(client, enrolled, clock, monkeypatch):
    # an attacker with the password spreads guesses over addresses; the account itself is counted
    monkeypatch.setattr(settings, "abuse_guard_enabled", True)
    real_current = site_settings.current
    monkeypatch.setattr(site_settings, "current", lambda: _Lowered(real_current()))
    monkeypatch.setattr(security, "client_ip", lambda request: request.headers.get("x-test-ip", "testclient"))
    security._login_failures_by_key.clear()
    security._login_failures_by_account.clear()
    try:
        _password_step(client)
        for n in range(3):
            r = client.post(
                "/admin/login/code",
                data={"code": "000000"},
                headers={"x-test-ip": f"203.0.113.{n}"},
                follow_redirects=False,
            )
            assert r.status_code == 401
        blocked = client.post(
            "/admin/login/code",
            data={"code": enrolled.at(clock.now)},
            headers={"x-test-ip": "203.0.113.9"},
            follow_redirects=False,
        )
        assert blocked.status_code == 429 and "Too many wrong codes" in blocked.text
    finally:
        security._login_failures_by_key.clear()
        security._login_failures_by_account.clear()


def test_a_right_code_clears_the_accounts_failures(client, ada, enrolled, clock, monkeypatch):
    monkeypatch.setattr(settings, "abuse_guard_enabled", True)
    security._login_failures_by_account.clear()
    try:
        _password_step(client)
        assert client.post("/admin/login/code", data={"code": "000000"}, follow_redirects=False).status_code == 401
        assert security._login_failures_by_account[security.authenticator_code_subject(ada["id"])]
        ok = client.post("/admin/login/code", data={"code": enrolled.at(clock.now)}, follow_redirects=False)
        assert ok.status_code == 303
        assert security.authenticator_code_subject(ada["id"]) not in security._login_failures_by_account
    finally:
        security._login_failures_by_key.clear()
        security._login_failures_by_account.clear()


def test_wrong_passwords_from_many_addresses_slow_the_name_but_never_refuse_the_right_one(
    client, enrolled, monkeypatch
):
    """Regression: the password step's account-wide budget refused the right
    password from every address once guesses spread over addresses (in any letter
    case) had spent it, so one griefer locked the admin out. Now a wrong password
    over the budget is answered after a delay, and the right password still signs
    in from another address."""
    monkeypatch.setattr(settings, "abuse_guard_enabled", True)
    monkeypatch.setattr(security, "_ACCOUNT_CEILING_PENALTY_SECONDS", 0)
    real_current = site_settings.current
    monkeypatch.setattr(site_settings, "current", lambda: _Lowered(real_current()))
    monkeypatch.setattr(security, "client_ip", lambda request: request.headers.get("x-test-ip", "testclient"))
    security._login_failures_by_key.clear()
    security._login_failures_by_account.clear()
    try:
        for n, name in enumerate(("ada", "ADA", " Ada ")):
            r = client.post(
                "/admin/login",
                data={"username": name, "password": "not the password"},
                headers={"x-test-ip": f"203.0.113.{n}"},
                follow_redirects=False,
            )
            assert r.status_code == 401
        wrong = client.post(
            "/admin/login",
            data={"username": "ada", "password": "still not it"},
            headers={"x-test-ip": "203.0.113.9"},
            follow_redirects=False,
        )
        assert wrong.status_code == 401 and "Wrong username or password" in wrong.text
        right = client.post(
            "/admin/login",
            data={"username": "ada", "password": PASSWORD},
            headers={"x-test-ip": "203.0.113.10"},
            follow_redirects=False,
        )
        assert right.status_code == 303
    finally:
        security._login_failures_by_key.clear()
        security._login_failures_by_account.clear()


def test_a_slowed_admin_password_step_holds_no_pooled_connection(client, enrolled, monkeypatch):
    """Regression: the admin password step's account-wide wait ran with the
    request's connection still checked out. It now runs with none held."""
    monkeypatch.setattr(settings, "abuse_guard_enabled", True)
    real_current = site_settings.current
    monkeypatch.setattr(site_settings, "current", lambda: _Lowered(real_current()))
    monkeypatch.setattr(security, "client_ip", lambda request: request.headers.get("x-test-ip", "testclient"))
    security._login_failures_by_key.clear()
    security._login_failures_by_account.clear()
    baseline = engine.pool.checkedout()
    held_during_wait: list[int] = []
    monkeypatch.setattr(
        security,
        "time",
        SimpleNamespace(
            time=time.time, sleep=lambda seconds: held_during_wait.append(engine.pool.checkedout() - baseline)
        ),
    )
    try:
        for n in range(4):
            r = client.post(
                "/admin/login",
                data={"username": "ada", "password": "not the password"},
                headers={"x-test-ip": f"203.0.113.{n + 1}"},
                follow_redirects=False,
            )
            assert r.status_code == 401
        assert held_during_wait and all(held == 0 for held in held_during_wait)
    finally:
        security._login_failures_by_key.clear()
        security._login_failures_by_account.clear()


def test_wrong_passwords_from_one_address_put_it_under_backoff(client, enrolled, monkeypatch):
    # the per-address budget refuses before the password is checked, the right one included
    monkeypatch.setattr(settings, "abuse_guard_enabled", True)
    security._login_failures_by_key.clear()
    security._login_failures_by_account.clear()
    try:
        for _ in range(5):  # login_backoff_threshold
            wrong = {"username": "ada", "password": "not the password"}
            assert client.post("/admin/login", data=wrong, follow_redirects=False).status_code == 401
        blocked = _password_step(client)
        assert blocked.status_code == 429 and "Too many wrong passwords" in blocked.text
    finally:
        security._login_failures_by_key.clear()
        security._login_failures_by_account.clear()
