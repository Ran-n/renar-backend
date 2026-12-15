#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/09 16:04:59.885673
Revised: 2026/12/09 16:10:40.284573

GET /auth/username-available: the signup's live check answers by the same rule
as the register route (users/registration.py), never cached, and has its own
per-IP limit in the guard, so typing never spends the register budget.
"""

import pytest
from conftest import PASSWORD, hard_delete, register
from fastapi import FastAPI
from fastapi.testclient import TestClient
from hypothesis import HealthCheck, given
from hypothesis import settings as hypothesis_settings
from hypothesis import strategies as st

from renar_backend import site_settings
from renar_backend.config import settings
from renar_backend.constants import USERNAME_INVISIBLE, USERNAME_MIXED_SCRIPT, USERNAME_NO_AT
from renar_backend.database import SessionLocal
from renar_backend.models import ReleasedUsername, User
from renar_backend.users import accounts, registration
from renar_backend.users.security import AbuseGuardMiddleware

pytestmark = pytest.mark.regression


def _check(client, name: str):
    return client.get("/auth/username-available", params={"username": name})


def test_a_free_name_is_available_and_never_cached(client):
    r = _check(client, "newcomer")
    assert r.status_code == 200
    assert r.json() == {"available": True, "reason": None, "message": None}
    assert r.headers["Cache-Control"] == "no-store"


@pytest.mark.parametrize("typed", ["Bob", "BOB", " bob ", "b0b"])
def test_any_spelling_of_a_taken_name_is_taken(client, typed):
    register(client, "bob")
    assert _check(client, typed).json() == {"available": False, "reason": "taken", "message": None}


def test_a_name_cooling_down_answers_like_a_taken_one(client):
    hard_delete(register(client, "gone")["id"])
    assert _check(client, "GONE").json() == {"available": False, "reason": "taken", "message": None}


@pytest.mark.parametrize(
    ("typed", "message"),
    [
        ("ab", "String should have at least 3 characters"),
        ("   ab   ", "String should have at least 3 characters"),
        ("x" * 51, "String should have at most 50 characters"),
        ("a@b.c", USERNAME_NO_AT),
        ("bоb", USERNAME_MIXED_SCRIPT),
        ("bob​", USERNAME_INVISIBLE),
        ("a\x00bc", "must not contain NUL bytes"),
    ],
)
def test_a_name_the_form_refuses_is_invalid_with_the_forms_message(client, typed, message):
    assert _check(client, typed).json() == {"available": False, "reason": "invalid", "message": message}


def test_a_missing_name_is_a_422(client):
    assert client.get("/auth/username-available").status_code == 422


_NAMES = st.one_of(
    st.sampled_from(["bob", "Bob", " bob", "b0b", "ab", "a@b", "bоb", "carol", "x" * 51]),
    st.text(min_size=0, max_size=8),
)


@hypothesis_settings(max_examples=40, deadline=None, suppress_health_check=[HealthCheck.function_scoped_fixture])
@given(name=_NAMES)
def test_available_exactly_when_the_register_route_takes_the_name(client, name):
    if _user_id("bob") is None:
        register(client, "bob")
    available = _check(client, name).json()["available"]
    r = client.post(
        "/auth/register",
        json={"accepts_terms": True, "username": name, "email": "fresh@example.com", "password": PASSWORD},
    )
    assert available == (r.status_code == 201), (name, r.status_code, r.text)
    if r.status_code == 201:
        _delete(r.json()["id"])


def _user_id(name: str) -> int | None:
    with SessionLocal() as db:
        return db.query(User.id).filter(User.username == name).scalar()


def _delete(user_id: int) -> None:
    """Gone without a cooldown, so the next example starts from the same names."""
    with SessionLocal() as db:
        accounts.delete_account(db.get(User, user_id), db)
        db.query(ReleasedUsername).delete()
        db.commit()


# ---------- the per-IP limit ----------


@pytest.fixture
def guarded(monkeypatch):
    """A small app with the guard on and a limit of 3 checks a minute."""
    monkeypatch.setattr(settings, "abuse_guard_enabled", True)
    monkeypatch.setattr(settings, "username_check_per_minute", 3)
    monkeypatch.setattr(settings, "auth_rate_limit_per_minute", 5)
    app = FastAPI()
    app.add_middleware(AbuseGuardMiddleware)

    @app.get("/auth/username-available")
    def check():
        return {"available": True}

    @app.post("/auth/register")
    def sign_up():
        return {"ok": True}

    return TestClient(app)


def test_over_the_limit_a_check_is_a_429_and_register_still_works(guarded):
    codes = [guarded.get("/auth/username-available").status_code for _ in range(4)]
    assert codes == [200, 200, 200, 429]
    assert int(guarded.get("/auth/username-available").headers["Retry-After"]) >= 1
    assert guarded.post("/auth/register").status_code == 200


def test_an_exempt_address_is_never_limited(guarded):
    with SessionLocal() as db:
        row = site_settings.get_site_settings(db)
        row.exempt_ips = [*row.exempt_ips, "testclient"]
        row.username_check_per_minute = 3
        db.commit()
    site_settings._cache_ts = 0.0
    assert all(guarded.get("/auth/username-available").status_code == 200 for _ in range(6))


def test_registration_rule_is_one_function():
    """identity_taken and the live check share _name_held, so they can't drift."""
    assert registration.identity_taken.__code__.co_names.count("_name_held") == 1
    assert registration.username_availability.__code__.co_names.count("_name_held") == 1
