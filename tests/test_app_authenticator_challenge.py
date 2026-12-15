#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 04:03:59.282529
Revised: 2026/12/15 12:12:39.752982

The sign-in challenge (users/login_challenge.py) opens only its own step and
expires, no other token passes as one, and the codes typed at the app's code
step spend one hard-capped budget per account (users/sign_in.py).
"""

import time
from types import SimpleNamespace

import jwt
import pytest
from _app_authenticator_helpers import (
    bearer,
    challenge,
    code_step,
    set_columns,
    signed_in,
    user_id,
)
from conftest import admin_headers

from renar_backend.config import settings
from renar_backend.database import SessionLocal
from renar_backend.models import User
from renar_backend.routers.auth_authenticator import START_AGAIN
from renar_backend.users import admin_session, login_challenge, security
from renar_backend.users.auth import create_access_token, hash_password, user_id_from_token
from renar_backend.users.login_challenge import EXPIRED

pytestmark = pytest.mark.regression

_TOO_MANY = "Too many failed sign-in attempts. Please try again later."


def test_a_challenge_is_no_access_token(client, armed):
    token = challenge(client)
    for path in ("/auth/me", "/auth/authenticator"):
        assert client.get(path, headers=bearer(token)).status_code == 401
    assert user_id_from_token(token) is None
    assert security._has_valid_token(SimpleNamespace(headers={"authorization": f"Bearer {token}"})) is False
    with SessionLocal() as db:
        assert admin_session.read_any_session(token, db) is None


def test_a_code_challenge_does_not_open_the_set_up(client, armed):
    r = client.post("/auth/authenticator/begin", headers=bearer(challenge(client)))
    assert (r.status_code, r.json()["detail"]) == (401, EXPIRED)


def test_an_enrol_challenge_does_not_open_the_code_step(client, ada):
    r = code_step(client, challenge(client, "ada"), "123456")
    assert (r.status_code, r.json()["detail"]) == (401, EXPIRED)


def test_an_access_token_or_a_panel_session_is_no_challenge(client, armed, admin_enabled):
    panel = admin_headers()["Cookie"].split("=", 1)[1]
    for token in (create_access_token(user_id()), panel, "not a token"):
        r = code_step(client, token, "123456")
        assert (r.status_code, r.json()["detail"]) == (401, EXPIRED)


def _forged(claims: dict, key: str = settings.secret_key) -> str:
    claims = {"aud": login_challenge.AUDIENCE, "exp": int(time.time()) + 60, **claims}
    return jwt.encode(claims, key, algorithm="HS256")


def test_an_expired_forged_or_orphaned_challenge_is_refused(client, armed):
    with SessionLocal() as db:
        user = db.get(User, user_id())
        old = login_challenge.issue(db, user, login_challenge.STAGE_CODE, now=time.time() - 3600)
    for token in (
        old,
        _forged({"sub": "nobody", "stage": "code"}),
        _forged({"sub": "999999", "stage": "code"}),
        _forged({"sub": str(user_id()), "stage": "code"}),  # no fingerprint
        _forged({"sub": str(user_id()), "stage": "code"}, key="another key of thirty-two bytes!!"),
    ):
        assert code_step(client, token, "123456").json()["detail"] == EXPIRED


def test_a_password_change_ends_the_challenge(client, armed, clock):
    token = challenge(client)
    set_columns(user_id(), password_hash=hash_password("a brand new password"))
    assert code_step(client, token, armed[0].at(clock.now)).json()["detail"] == EXPIRED


def test_turning_the_authenticator_off_ends_the_challenge(client, armed, clock):
    totp = armed[0]
    headers = signed_in(client, totp, clock)
    token = challenge(client)
    clock.tick()
    assert (
        client.post("/auth/authenticator/disable", json={"code": totp.at(clock.now)}, headers=headers).status_code
        == 204
    )
    assert code_step(client, token, "123456").json()["detail"] == EXPIRED


def test_a_code_challenge_signs_in_once(client, armed, clock):
    """Regression: a code challenge stayed good after its sign-in succeeded, so the
    same challenge could be used again with a fresh code until it expired."""
    totp = armed[0]
    token = challenge(client)
    assert code_step(client, token, "000000").status_code == 401  # a wrong code doesn't spend the challenge
    assert code_step(client, token, totp.at(clock.now)).status_code == 200
    clock.tick()
    r = code_step(client, token, totp.at(clock.now))
    assert (r.status_code, r.json()["detail"]) == (401, EXPIRED)


def test_a_spent_challenge_never_uses_up_a_recovery_code(client, armed, clock):
    """Regression: read() never checked the spent list, so a spent challenge sent
    with a fresh recovery code used that code up and then answered 401."""
    totp, codes = armed
    token = challenge(client)
    assert code_step(client, token, totp.at(clock.now)).status_code == 200

    r = code_step(client, token, codes[0])

    assert (r.status_code, r.json()["detail"]) == (401, EXPIRED)
    assert code_step(client, challenge(client), codes[0]).status_code == 200  # still unused


# ---------------------------------------------------------------- the code budget


def test_wrong_codes_spend_a_hard_capped_budget(client, armed, clock, guard_on):
    token = challenge(client)
    for _ in range(5):  # login_backoff_threshold, per account and address
        assert code_step(client, token, "000000").status_code == 401

    r = code_step(client, token, armed[0].at(clock.now))

    assert (r.status_code, r.json()["detail"]) == (429, _TOO_MANY)
    assert r.headers["retry-after"]


def test_a_reused_step_spends_nothing_and_a_right_code_refunds(client, armed, clock, guard_on):
    subject = security.authenticator_code_subject(user_id())
    code = armed[0].at(clock.now)
    assert code_step(client, challenge(client), "000000").status_code == 401
    assert code_step(client, challenge(client), code).status_code == 200
    assert subject not in security._login_failures_by_account

    assert code_step(client, challenge(client), "000000").status_code == 401
    for _ in range(6):  # past login_backoff_threshold: only the wrong guess stays counted
        assert code_step(client, challenge(client), code).status_code == 401
    assert len(security._login_failures_by_account[subject]) == 1


def test_a_set_up_without_a_pending_secret_spends_nothing(client, ada, guard_on):
    token = challenge(client, "ada")
    for _ in range(6):
        r = client.post("/auth/authenticator/confirm", json={"code": "123456"}, headers=bearer(token))
        assert r.json()["detail"] == START_AGAIN
    assert not security._login_failures_by_account.get(security.authenticator_code_subject(ada["id"]))


def test_wrong_set_up_codes_spend_the_same_budget(client, ada, guard_on):
    headers = bearer(challenge(client, "ada"))
    client.post("/auth/authenticator/begin", headers=headers)
    for _ in range(5):
        assert client.post("/auth/authenticator/confirm", json={"code": "000000"}, headers=headers).status_code == 400
    r = client.post("/auth/authenticator/confirm", json={"code": "000000"}, headers=headers)
    assert (r.status_code, r.json()["detail"]) == (429, _TOO_MANY)


def test_a_detached_user_reports_no_authenticator():
    assert User(username="nobody").authenticator_enabled is False


def test_a_set_up_with_no_token_at_all_is_refused(client):
    r = client.post("/auth/authenticator/begin", headers=bearer("not-a-jwt"))
    assert (r.status_code, r.json()["detail"]) == (401, "Invalid or expired token")


def test_consuming_a_spent_challenge_again_is_refused_and_its_mark_goes_once_it_expires(client, armed, monkeypatch):
    from fastapi import HTTPException

    with SessionLocal() as db:
        token = login_challenge.issue(db, db.get(User, user_id()), login_challenge.STAGE_CODE)
    jti = jwt.decode(token, options={"verify_signature": False})["jti"]
    login_challenge.consume(token)
    with pytest.raises(HTTPException) as refused:
        login_challenge.consume(token)  # a second sign-in racing the first
    assert refused.value.detail == EXPIRED

    later = time.time() + login_challenge.LIFETIME_SECONDS + 1
    monkeypatch.setattr(login_challenge.time, "time", lambda: later)
    assert login_challenge._already_spent("another") is False
    assert jti not in login_challenge._spent
