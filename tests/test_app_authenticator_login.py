#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 04:03:59.246942
Revised: 2026/12/10 04:04:14.152917

The app's sign-in with an authenticator (users/sign_in.py, POST /auth/login and
/auth/login/code): the password alone gives no token to an account with an
authenticator or a role, the code step signs in once per code and re-checks
the account, and an admin is made to set one up first.
"""

import pyotp
import pytest
from _admin_account_helpers import enrol
from _admin_account_helpers import sign_in as panel_sign_in
from _app_authenticator_helpers import (
    bearer,
    challenge,
    code_step,
    password_step,
    set_columns,
    user_id,
)
from conftest import register

from renar_backend.database import SessionLocal
from renar_backend.models import LoginEvent, User, utcnow
from renar_backend.routers.auth_authenticator import START_AGAIN
from renar_backend.users import sign_in
from renar_backend.users.login_challenge import EXPIRED

pytestmark = pytest.mark.regression

_LONG_AGO = utcnow().replace(year=2000)


def _logins(uid: int) -> int:
    with SessionLocal() as db:
        return db.query(LoginEvent).filter(LoginEvent.user_id == uid).count()


# ---------------------------------------------------------------- the password step


def test_an_account_without_an_authenticator_signs_in_with_the_password(client):
    register(client, "alice")
    r = password_step(client)
    assert r.status_code == 200 and r.json()["token_type"] == "bearer"
    assert client.get("/auth/me", headers=bearer(r.json()["access_token"])).json()["authenticator_enabled"] is False


def test_the_password_alone_gets_a_code_challenge_and_no_token(client, armed):
    before = _logins(user_id())

    r = password_step(client)

    assert r.status_code == 401
    assert r.json()["detail"] == "code_required" and r.json()["challenge"] and "access_token" not in r.json()
    assert _logins(user_id()) == before  # nothing recorded on the password alone


def test_the_right_code_signs_in_and_records_the_login(client, armed, clock):
    before = _logins(user_id())
    r = code_step(client, challenge(client), armed[0].at(clock.now))

    assert r.status_code == 200
    assert client.get("/auth/me", headers=bearer(r.json()["access_token"])).json()["authenticator_enabled"] is True
    assert _logins(user_id()) == before + 1


def test_a_wrong_code_is_refused(client, armed):
    r = code_step(client, challenge(client), "000000")
    assert (r.status_code, r.json()["detail"]) == (401, sign_in.WRONG_CODE)


def test_a_used_time_step_is_never_accepted_again(client, armed, clock):
    code = armed[0].at(clock.now)
    assert code_step(client, challenge(client), code).status_code == 200

    r = code_step(client, challenge(client), code)

    assert (r.status_code, r.json()["detail"]) == (401, sign_in.WRONG_CODE)


def test_a_recovery_code_signs_in_once(client, armed):
    codes = armed[1]
    assert code_step(client, challenge(client), codes[0].upper()).status_code == 200
    assert code_step(client, challenge(client), codes[0]).status_code == 401
    assert code_step(client, challenge(client), codes[1]).status_code == 200


def test_the_code_step_cancels_a_pending_deletion_the_password_alone_does_not(client, armed, clock):
    set_columns(user_id(), deletion_requested_at=utcnow())

    token = challenge(client)
    with SessionLocal() as db:
        assert db.get(User, user_id()).deletion_requested_at is not None
    assert code_step(client, token, armed[0].at(clock.now)).status_code == 200
    with SessionLocal() as db:
        assert db.get(User, user_id()).deletion_requested_at is None


def test_a_ban_between_the_steps_refuses_the_code(client, armed, clock):
    token = challenge(client)
    set_columns(user_id(), banned=True)
    r = code_step(client, token, armed[0].at(clock.now))
    assert (r.status_code, r.json()["detail"]) == (403, "This account has been banned")


def test_an_unconfirmed_address_past_its_grace_is_refused_before_any_challenge(client, armed):
    set_columns(user_id(), email_confirmed=False, created_at=_LONG_AGO)
    r = password_step(client)
    assert r.status_code == 403 and r.json() == {"detail": "email_not_confirmed"}


def test_the_grace_running_out_between_the_steps_refuses_the_code(client, armed, clock):
    token = challenge(client)
    set_columns(user_id(), email_confirmed=False, created_at=_LONG_AGO)
    assert code_step(client, token, armed[0].at(clock.now)).json() == {"detail": "email_not_confirmed"}


# ---------------------------------------------------------------- an account with a role


def test_an_admin_with_only_the_right_password_gets_no_token_and_sets_one_up(client, ada, clock):
    r = password_step(client, "ada")
    assert r.status_code == 403
    assert r.json()["detail"] == "authenticator_required" and "access_token" not in r.json()
    enrol_headers = bearer(r.json()["challenge"])

    secret = client.post("/auth/authenticator/begin", headers=enrol_headers).json()
    assert secret["otpauth_uri"].startswith("otpauth://totp/") and "ada" in secret["otpauth_uri"]
    wrong = client.post("/auth/authenticator/confirm", json={"code": "000000"}, headers=enrol_headers)
    assert (wrong.status_code, wrong.json()["detail"]) == (400, sign_in.WRONG_CODE)
    code = pyotp.TOTP(secret["secret"]).at(clock.now)

    done = client.post("/auth/authenticator/confirm", json={"code": code}, headers=enrol_headers)

    assert done.status_code == 200
    assert len(done.json()["recovery_codes"]) == 10 and done.json()["token_type"] == "bearer"
    assert client.get("/auth/me", headers=bearer(done.json()["access_token"])).status_code == 200
    assert _logins(ada["id"]) == 1
    # the set-up bumped the version: the challenge is spent
    again = client.post("/auth/authenticator/begin", headers=enrol_headers)
    assert (again.status_code, again.json()["detail"]) == (401, EXPIRED)


def test_the_app_set_up_is_the_panels_too(client, ada, clock):
    enrol_headers = bearer(challenge(client, "ada"))
    secret = client.post("/auth/authenticator/begin", headers=enrol_headers).json()["secret"]
    totp = pyotp.TOTP(secret)
    client.post("/auth/authenticator/confirm", json={"code": totp.at(clock.now)}, headers=enrol_headers)
    clock.tick()

    r = panel_sign_in(client, code=totp.at(clock.now))

    assert (r.status_code, r.headers["location"]) == (303, "/admin")


def test_the_panel_set_up_is_the_apps_too(client, ada, clock):
    totp = enrol(client, clock)[0]
    clock.tick()
    r = password_step(client, "ada")
    assert r.json()["detail"] == "code_required"
    assert code_step(client, r.json()["challenge"], totp.at(clock.now)).status_code == 200


def test_an_enrol_challenge_for_a_banned_account_is_refused(client, ada):
    token = challenge(client, "ada")
    set_columns(ada["id"], banned=True)
    assert client.post("/auth/authenticator/begin", headers=bearer(token)).status_code == 403


def test_confirm_without_begin_asks_to_start_again(client, ada):
    r = client.post("/auth/authenticator/confirm", json={"code": "123456"}, headers=bearer(challenge(client, "ada")))
    assert (r.status_code, r.json()["detail"]) == (400, START_AGAIN)
