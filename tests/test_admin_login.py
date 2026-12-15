#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/09 23:21:23.769899
Revised: 2026/12/15 02:34:18.608004

Admin panel sign-in: the login page (username + password + authenticator
code), the session cookie, its expiry and invalidation, logout, the strike
on a failed sign-in, and the API token the APK upload script uses instead.

Signs in as the suite's ``root`` admin account with a known authenticator
secret. Runs on the real Postgres test schema; strikes land in the real
``strikes`` table. Time is frozen in the middle of a TOTP step
(``frozen_now``) so a code computed by the test can't roll over mid-test.
"""

import time
import types
from dataclasses import dataclass
from urllib.parse import parse_qs, quote, urlsplit

import jwt
import pyotp
import pytest
from conftest import ADMIN_API_TOKEN, ADMIN_CREDS

from renar_backend import site_settings
from renar_backend.config import settings
from renar_backend.database import SessionLocal
from renar_backend.models import AdminAccount, Strike, User, UserAuthenticator
from renar_backend.users import admin_accounts, admin_crypto, admin_session, authenticator
from renar_backend.users.auth import create_access_token

pytestmark = pytest.mark.regression

USER, PASSWORD = ADMIN_CREDS
TOTP_SEED = "JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP"
TOTP = pyotp.TOTP(TOTP_SEED)


@pytest.fixture
def admin_enabled(admin_enabled, tmp_path, monkeypatch):
    """The suite's ``root`` admin, with ``TOTP_SEED`` as its authenticator."""
    monkeypatch.setattr(settings, "admin_key_file", str(tmp_path / "admin.key"))
    with SessionLocal() as db:
        account = db.query(AdminAccount).one()
        sealed = admin_crypto.encrypt(admin_accounts.secret_key(db), account.user_id, TOTP_SEED)
        db.add(UserAuthenticator(user_id=account.user_id, secret_enc=sealed))
        db.commit()
    return admin_enabled


def _root_session(now: float | None = None) -> str:
    with SessionLocal() as db:
        account = db.query(AdminAccount).one()
        return admin_session.issue_account_session(account, db.get(User, account.user_id), now=now)


@pytest.fixture
def frozen_now(monkeypatch):
    """A clock frozen mid-step, 15-45 s in the past: never ahead of pyjwt's
    own (unfrozen) clock, which rejects an ``iat`` in the future."""
    now = (int(time.time()) // 30) * 30 - 15
    clock = types.SimpleNamespace(time=lambda: now)
    monkeypatch.setattr(admin_session, "time", clock)  # the cookie's iat
    monkeypatch.setattr(authenticator, "time", clock)  # the code's time step
    return now


@dataclass(frozen=True)
class _Attempt:
    username: str = USER
    password: str = PASSWORD
    code: str | None = None
    next_path: str | None = None
    now: float | None = None


def login(client, **attempt):
    spec = _Attempt(**attempt)
    data = {"username": spec.username, "password": spec.password}
    if spec.next_path is not None:
        data["next"] = spec.next_path
    r = client.post("/admin/login", data=data, follow_redirects=False)
    if r.status_code != 303:
        return r
    step = urlsplit(r.headers["location"])
    code = spec.code if spec.code is not None else TOTP.at(spec.now)
    next_path = parse_qs(step.query).get("next", [""])[0]
    return client.post(step.path, data={"code": code, "next": next_path}, follow_redirects=False)


def strike_count() -> int:
    with SessionLocal() as db:
        row = db.query(Strike).filter(Strike.ip == "testclient").first()
        return row.count if row else 0


# ---------- configuration ----------


def test_unconfigured_returns_503(client):
    """No account holds a role: the panel names the command that grants one."""
    r = client.get("/admin", follow_redirects=False)
    assert r.status_code == 503
    assert "uv run admin-grant" in r.json()["detail"]
    assert client.get("/admin/login").status_code == 503
    assert login(client, code="123456").status_code == 503


# ---------- logged-out access ----------


def test_get_redirects_to_login_with_next(client, admin_enabled):
    r = client.get("/admin/users?q=a", follow_redirects=False)
    assert r.status_code == 303
    assert r.headers["location"] == f"/admin/login?next={quote('/admin/users?q=a', safe='')}"


def test_post_without_session_is_401(client, admin_enabled, alice):
    user, _ = alice
    r = client.post(f"/admin/users/{user['id']}/delete", follow_redirects=False)
    assert r.status_code == 401
    assert "Session expired" in r.text
    with SessionLocal() as db:
        assert db.get(User, user["id"]) is not None


def test_login_page_renders_form(client, admin_enabled):
    r = client.get("/admin/login?next=/admin/users")
    assert r.status_code == 200
    for needle in (
        'name="username"',
        'autocomplete="current-password"',
        'value="/admin/users"',
        # the renar tile in the tab and the renar mark in the topbar
        'href="/favicon.ico"',
        'class="logo mark"',
        'viewBox="0 0 512 512"',
    ):
        assert needle in r.text
    assert 'name="code"' not in r.text  # the code is the second step, asked only of an account with one
    assert "M7 11V7a5 5 0 0 1 10 0v4" not in r.text  # the old padlock is gone
    assert "data:image/svg+xml" not in r.text  # blocked by the panel's CSP in Firefox


def test_login_mark_uses_the_dark_palette(client, admin_enabled):
    """The inline mark is recoloured for the dark topbar: light spiral,
    tan dot, sage rings, and nothing left of the light-background colours."""
    text = client.get("/admin/login").text
    for colour in ('fill="#e9e5da"', 'fill="#c99b6c"', 'stroke="#6fa391"'):
        assert colour in text
    for old_colour in ("#26282a", "#a67a4f", "#3f6c5f"):
        assert old_colour not in text


def test_session_expired_page_has_logo_topbar(client, admin_enabled, alice):
    """The session-expired screen carries the same topbar as sign-in."""
    user, _ = alice
    r = client.post(f"/admin/users/{user['id']}/delete", follow_redirects=False)
    assert r.status_code == 401
    assert "Session expired" in r.text
    login = client.get("/admin/login").text
    start, end = login.index('<header class="topbar">'), login.index("</header>")
    assert login[start:end] in r.text
    assert 'class="logo mark"' in r.text
    assert 'href="/favicon.ico"' in r.text


# ---------- signing in ----------


def test_login_success_sets_cookie_and_redirects(client, admin_enabled, frozen_now):
    r = login(client, next_path="/admin/users", now=frozen_now)
    assert r.status_code == 303
    assert r.headers["location"] == "/admin/users"
    cookie = r.headers["set-cookie"]
    assert cookie.startswith(f"{admin_session.COOKIE_NAME}=")
    lowered = cookie.lower()
    assert "httponly" in lowered
    assert "samesite=strict" in lowered
    assert "path=/admin" in lowered
    assert f"max-age={admin_session.SESSION_SECONDS}" in lowered
    assert "secure" not in lowered  # plain http here; https sets it
    # the client's jar now holds the session
    assert client.get("/admin/users", follow_redirects=False).status_code == 200


@pytest.mark.parametrize(
    ("overrides", "error"),
    [
        ({"password": PASSWORD[::-1]}, "Wrong username or password."),
        ({"username": "rooot"}, "Wrong username or password."),
        ({"code": "000000"}, "Wrong code."),
    ],
    ids=["wrong_password", "wrong_username", "wrong_code"],
)
def test_wrong_credentials(client, admin_enabled, frozen_now, overrides, error):
    if overrides.get("code") == TOTP.at(frozen_now):
        overrides = {"code": "111111"}
    r = login(client, now=frozen_now, **overrides)
    assert r.status_code == 401
    assert error in r.text
    assert "set-cookie" not in r.headers
    # the username is kept, the password is not echoed back
    assert PASSWORD not in r.text


def test_non_numeric_or_short_code_rejected(client, admin_enabled, frozen_now):
    assert login(client, code="abcdef", now=frozen_now).status_code == 401
    assert login(client, code=TOTP.at(frozen_now)[:5], now=frozen_now).status_code == 401


def test_code_with_space_accepted(client, admin_enabled, frozen_now):
    code = TOTP.at(frozen_now)
    assert login(client, code=f"{code[:3]} {code[3:]}").status_code == 303


def test_code_previous_step_accepted(client, admin_enabled, frozen_now):
    assert login(client, code=TOTP.at(frozen_now - 30)).status_code == 303


def test_code_next_step_accepted(client, admin_enabled, frozen_now):
    assert login(client, code=TOTP.at(frozen_now + 30)).status_code == 303


def test_code_two_steps_old_rejected(client, admin_enabled, frozen_now):
    code = TOTP.at(frozen_now - 60)
    if code in {TOTP.at(frozen_now + d) for d in (-30, 0, 30)}:
        pytest.skip("two-steps-old code collides with an accepted one")
    assert login(client, code=code).status_code == 401


def test_code_replay_rejected(client, admin_enabled, frozen_now):
    code = TOTP.at(frozen_now)
    assert login(client, code=code).status_code == 303
    client.cookies.clear()
    assert login(client, code=code).status_code == 401


def test_older_step_after_newer_rejected(client, admin_enabled, frozen_now):
    """Signing in with the current code burns the previous step's too."""
    assert login(client, code=TOTP.at(frozen_now)).status_code == 303
    client.cookies.clear()
    assert login(client, code=TOTP.at(frozen_now - 30)).status_code == 401


@pytest.mark.parametrize(
    "target",
    [
        "//evil.com",
        "https://evil.com",
        "/admin-evil",
        "/elsewhere",
        "/admin\\..\\x",
        "/admin/../x",
        "/admin/..",
        "/admin/.%2e//evil.example",  # browsers resolve encoded dot segments too
        "/admin/%2E%2E/x",
        "/admin//evil.example",
        "",
        "/adminx",
        "/admin/%0d%0aSet-Cookie:x=1",  # a CR/LF can't go into the Location header
        "/admin/\r\nx",
    ],
)
def test_unsafe_next_ignored(client, admin_enabled, frozen_now, target):
    r = login(client, next_path=target, now=frozen_now)
    assert r.status_code == 303
    assert r.headers["location"] == "/admin"


def test_safe_next_kept(client, admin_enabled, frozen_now):
    r = login(client, next_path="/admin/users?page=2", now=frozen_now)
    assert r.headers["location"] == "/admin/users?page=2"


def test_logged_in_get_login_goes_to_the_asked_page(client, admin_enabled):
    r = client.get("/admin/login?next=/admin/users", headers=admin_enabled, follow_redirects=False)
    assert (r.status_code, r.headers["location"]) == (303, "/admin/users")


def test_logged_in_get_login_redirects_home(client, admin_enabled):
    r = client.get("/admin/login", headers=admin_enabled, follow_redirects=False)
    assert r.status_code == 303
    assert r.headers["location"] == "/admin"


# ---------- strikes ----------


def test_failed_login_records_strike(client, admin_enabled, frozen_now):
    assert strike_count() == 0
    login(client, password="nope", now=frozen_now)
    assert strike_count() == 1


def test_failed_login_exempt_ip_no_strike(client, admin_enabled, frozen_now):
    with SessionLocal() as db:
        row = site_settings.get_site_settings(db)
        row.exempt_ips = [*row.exempt_ips, "testclient"]
        db.commit()
    site_settings._cache_ts = 0.0
    assert login(client, password="nope", now=frozen_now).status_code == 401
    assert strike_count() == 0


def test_successful_login_records_no_strike(client, admin_enabled, frozen_now):
    login(client, now=frozen_now)
    assert strike_count() == 0


# ---------- session validity ----------


def test_expired_session_redirects(client, admin_enabled):
    token = _root_session(now=time.time() - admin_session.SESSION_SECONDS - 5)
    r = client.get("/admin", headers={"Cookie": f"{admin_session.COOKIE_NAME}={token}"}, follow_redirects=False)
    assert r.status_code == 303
    assert r.headers["location"].startswith("/admin/login")


def test_user_access_token_not_admin_session(client, admin_enabled, alice):
    user, _ = alice
    token = create_access_token(user["id"])
    r = client.get("/admin", headers={"Cookie": f"{admin_session.COOKIE_NAME}={token}"}, follow_redirects=False)
    assert r.status_code == 303


def test_admin_session_not_accepted_as_app_token(client, admin_enabled):
    token = _root_session()
    assert client.get("/auth/me", headers={"Authorization": f"Bearer {token}"}).status_code == 401


def test_forged_session_rejected(client, admin_enabled):
    claims = jwt.decode(_root_session(), settings.secret_key, algorithms=["HS256"], audience=admin_session.AUDIENCE)
    forged = jwt.encode(claims, "some-other-key-0123456789abcdef0123", algorithm="HS256")
    r = client.get("/admin", headers={"Cookie": f"{admin_session.COOKIE_NAME}={forged}"}, follow_redirects=False)
    assert r.status_code == 303


def test_garbage_cookie_redirects(client, admin_enabled):
    r = client.get("/admin", headers={"Cookie": f"{admin_session.COOKIE_NAME}=not-a-jwt"}, follow_redirects=False)
    assert r.status_code == 303


# ---------- logout ----------


def test_logout_clears_cookie(client, admin_enabled, frozen_now):
    login(client, now=frozen_now)
    assert client.get("/admin", follow_redirects=False).status_code == 200
    r = client.post("/admin/logout", follow_redirects=False)
    assert r.status_code == 303
    assert r.headers["location"] == "/admin/login"
    cookie = r.headers["set-cookie"].lower()
    assert cookie.startswith(f"{admin_session.COOKIE_NAME}=")
    assert "max-age=0" in cookie
    assert client.get("/admin", follow_redirects=False).status_code == 303


def test_logout_get_not_allowed(client, admin_enabled):
    assert client.get("/admin/logout", headers=admin_enabled).status_code == 405


# ---------- API token (scripts: the APK upload) ----------


def test_api_token_reaches_upload_route(client, admin_enabled):
    r = client.post("/admin/app-releases/999/delete", headers={"Authorization": f"Bearer {ADMIN_API_TOKEN}"})
    assert r.status_code == 404  # authorised; the release just doesn't exist


def test_wrong_api_token_401(client, admin_enabled):
    r = client.post("/admin/app-releases/999/delete", headers={"Authorization": "Bearer nope"})
    assert r.status_code == 401


def test_basic_auth_on_api_route_401(client, admin_enabled):
    r = client.post("/admin/app-releases/999/delete", auth=ADMIN_CREDS)
    assert r.status_code == 401


def test_api_token_unset_never_matches(client, admin_enabled, monkeypatch):
    monkeypatch.setattr(settings, "admin_api_token", "")
    r = client.post("/admin/app-releases/999/delete", headers={"Authorization": "Bearer "})
    assert r.status_code == 401


def test_api_token_does_not_open_html_pages(client, admin_enabled):
    r = client.get("/admin", headers={"Authorization": f"Bearer {ADMIN_API_TOKEN}"}, follow_redirects=False)
    assert r.status_code == 303


def test_unicode_digits_are_an_ordinary_wrong_code(client, admin_enabled, frozen_now):
    """str.isdigit() accepts them and compare_digest refuses them: that was a
    500, and no strike."""
    r = login(client, code="\u0661\u0662\u0663\u0664\u0665\u0666")
    assert (r.status_code, strike_count()) == (401, 1)


def test_non_ascii_api_token_is_an_ordinary_wrong_one(client, admin_enabled):
    r = client.post("/admin/app-releases/999/delete", headers={b"Authorization": "Bearer tökén".encode("latin-1")})
    assert r.status_code == 401
