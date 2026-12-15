#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 04:37:13.772223
Revised: 2026/12/14 04:37:13.772223


Every refusal caught inside the sign-in and token code leaves a log line that
names the kind of error, never the token, the hash or the typed value."""

import logging
from types import SimpleNamespace

import pytest

from renar_backend.database import SessionLocal
from renar_backend.users import login_challenge, registration, security
from renar_backend.users.auth import hash_password, user_id_from_token, verify_password

pytestmark = pytest.mark.regression

_SECRET_TOKEN = "not-a-token-but-a-secret-looking-value"


def test_a_password_hash_that_cannot_be_checked_is_logged_by_type(caplog):
    with caplog.at_level(logging.DEBUG, logger="renar_backend"):
        assert verify_password("pw", "not-a-bcrypt-hash") is False
    assert "password check refused: ValueError" in caplog.text
    assert "not-a-bcrypt-hash" not in caplog.text


def test_a_bearer_token_that_does_not_decode_is_logged_without_it(caplog):
    with caplog.at_level(logging.DEBUG, logger="renar_backend"):
        assert user_id_from_token(_SECRET_TOKEN) is None
    assert "bearer token not usable: DecodeError" in caplog.text
    assert _SECRET_TOKEN not in caplog.text


def test_a_scanner_check_of_a_bad_bearer_token_is_logged_without_it(caplog):
    request = SimpleNamespace(headers={"authorization": f"Bearer {_SECRET_TOKEN}"})
    with caplog.at_level(logging.DEBUG, logger="renar_backend"):
        assert security._has_valid_token(request) is False
    assert "bearer token not valid for the scanner check: DecodeError" in caplog.text
    assert _SECRET_TOKEN not in caplog.text


def test_a_value_that_is_not_a_sign_in_challenge_is_logged(caplog):
    with caplog.at_level(logging.DEBUG, logger="renar_backend"):
        assert login_challenge.is_challenge(_SECRET_TOKEN) is False
    assert "token is not a sign-in challenge: DecodeError" in caplog.text
    assert _SECRET_TOKEN not in caplog.text


def test_a_username_the_signup_rules_refuse_is_logged_by_type(caplog):
    with SessionLocal() as db, caplog.at_level(logging.DEBUG, logger="renar_backend"):
        answer = registration.username_availability("!!", db)
    assert answer.available is False
    assert "username refused by the signup rules: ValidationError" in caplog.text
    assert "!!" not in caplog.text


def test_a_refused_account_deletion_is_logged_by_status(client, alice, caplog):
    with caplog.at_level(logging.INFO, logger="renar_backend"):
        r = client.post("/auth/account-deletion", data={"username": "alice", "password": "wrong-password"})
    assert r.status_code == 200
    assert "account deletion request refused: HTTP 401" in caplog.text
    assert "wrong-password" not in caplog.text


def test_hashing_still_round_trips_next_to_the_logging():
    assert verify_password("pw", hash_password("pw")) is True
