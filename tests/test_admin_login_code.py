#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/07 14:16:43.927740
Revised: 2026/12/07 15:39:20.249959

The admin sign-in's second step (routers/admin/login_code.py): an account
with an authenticator passes its password into a short ``code`` session that
opens only the code page; the code (or a recovery code) then opens the panel.
An account without one is sent to set it up instead, never asked for a code.
"""

import time
from urllib.parse import quote

import pytest
from _admin_account_helpers import enrol, recovery_codes, strikes
from conftest import PASSWORD

from renar_backend.database import SessionLocal
from renar_backend.models import AdminAccount, Strike, User
from renar_backend.routers.admin import _html
from renar_backend.users import admin_login, admin_session, request_limits, security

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
    assert client.get("/admin/login", follow_redirects=False).headers["location"] == "/admin/login/code"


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
        assert admin_login.check_code(db, ada["id"], enrolled.at(clock.now)) is None
    r = client.post("/admin/login/code", data={"code": enrolled.at(clock.now)}, follow_redirects=False)
    assert r.status_code == 303 and r.headers["location"] == "/admin/login"


def test_check_code_refuses_an_unknown_or_unenrolled_account(client, ada):
    with SessionLocal() as db:
        assert admin_login.check_code(db, 999999, "123456") is None
        assert admin_login.check_code(db, ada["id"], "123456") is None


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
