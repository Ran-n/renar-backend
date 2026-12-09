#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/09 08:50:40.895682
Revised: 2026/12/09 09:52:24.026520

Confirming with an authenticator code while signed in (routers/admin/_reauth.py):
Pair a phone and New recovery codes. A wrong or just-used code is refused with
its own message and never an abuse strike; wrong guesses spend the account's
code budget instead, a just-used code spends nothing, and a right code refunds it.

Regression: on 2026-12-09 an admin signed in, opened Pair a phone and typed
the code still on the authenticator's screen; the reused code counted as a
failed admin sign-in and banned the admin's IP for an hour.
"""

import pytest
from _admin_account_helpers import strikes

from renar_backend.config import settings
from renar_backend.database import SessionLocal
from renar_backend.models import AdminAccount, User
from renar_backend.routers.admin._reauth import JUST_USED
from renar_backend.routers.admin.login_code import TOO_MANY_CODES
from renar_backend.users import admin_login, security

_ROUTES = ("/admin/devices/pair-code", "/admin/security/recovery-codes")


@pytest.fixture
def guard_on(monkeypatch):
    monkeypatch.setattr(settings, "abuse_guard_enabled", True)
    security._login_failures_by_key.clear()
    security._login_failures_by_account.clear()
    yield
    security._login_failures_by_key.clear()
    security._login_failures_by_account.clear()


@pytest.mark.parametrize("route", _ROUTES)
def test_the_code_just_used_to_sign_in_is_refused_with_its_own_message(client, enrolled, clock, issued, route):
    r = client.post(route, data={"code": enrolled.at(clock.now)})

    assert r.status_code == 401 and "That code was just used" in r.text
    assert strikes() == 0 and not issued
    assert client.get("/admin/", follow_redirects=False).status_code == 200  # still signed in


def test_the_next_code_pairs_after_a_reused_one(client, enrolled, clock, issued):
    client.post("/admin/devices/pair-code", data={"code": enrolled.at(clock.now)})
    clock.tick()

    r = client.post("/admin/devices/pair-code", data={"code": enrolled.at(clock.now)})

    assert r.status_code == 200 and "<svg" in r.text and len(issued) == 1


@pytest.mark.parametrize("route", _ROUTES)
def test_a_wrong_code_is_refused_without_a_strike(client, enrolled, clock, issued, route):
    r = client.post(route, data={"code": "000000"})

    assert r.status_code == 401 and "Wrong code." in r.text and JUST_USED not in r.text
    assert strikes() == 0


@pytest.mark.parametrize("route", _ROUTES)
def test_wrong_codes_spend_the_accounts_code_budget(client, ada, enrolled, clock, issued, guard_on, route):
    for _ in range(5):  # login_backoff_threshold, per account and address
        assert client.post(route, data={"code": "000000"}).status_code == 401
    clock.tick()

    blocked = client.post(route, data={"code": enrolled.at(clock.now)})

    assert blocked.status_code == 429 and TOO_MANY_CODES in blocked.text
    assert strikes() == 0 and not issued


@pytest.mark.parametrize("route", _ROUTES)
def test_a_reused_code_spends_no_budget(client, ada, enrolled, clock, issued, guard_on, route):
    assert client.post(route, data={"code": "000000"}).status_code == 401
    for _ in range(6):  # past login_backoff_threshold: only the wrong guess stays counted
        r = client.post(route, data={"code": enrolled.at(clock.now)})
        assert r.status_code == 401 and JUST_USED in r.text
    assert len(security._login_failures_by_account[security.admin_code_subject(ada["id"])]) == 1
    assert strikes() == 0


def test_a_right_code_refunds_the_budget(client, ada, enrolled, clock, issued, guard_on):
    subject = security.admin_code_subject(ada["id"])
    assert client.post("/admin/devices/pair-code", data={"code": "000000"}).status_code == 401
    assert security._login_failures_by_account[subject]
    clock.tick()

    assert client.post("/admin/devices/pair-code", data={"code": enrolled.at(clock.now)}).status_code == 200
    assert subject not in security._login_failures_by_account


def test_check_authenticator_code_tells_wrong_from_reused(client, enrolled, clock):
    with SessionLocal() as db:
        account = db.query(AdminAccount).join(User).filter(User.username == "ada").one()
        clock.tick()
        code = enrolled.at(clock.now)
        assert admin_login.check_authenticator_code(db, account, "000000") is admin_login.CodeCheck.WRONG
        assert admin_login.check_authenticator_code(db, account, code) is admin_login.CodeCheck.ACCEPTED
        assert admin_login.check_authenticator_code(db, account, code) is admin_login.CodeCheck.REUSED
        assert admin_login.use_authenticator_code(db, account, code) is False
