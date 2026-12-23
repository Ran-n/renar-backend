#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 04:03:59.207979
Revised: 2026/12/23 12:38:11.789436

Shared helpers for the tests of the app's authenticator (routers/auth_authenticator.py,
users/sign_in.py): the password step, turning an authenticator on through the
API, and the guard switched on with clean budgets.
"""

import pyotp
import pytest
from conftest import PASSWORD, login, register

from renar_backend.config import settings
from renar_backend.database import SessionLocal
from renar_backend.models import User
from renar_backend.users import security


def password_step(client, username="alice", password=PASSWORD):
    return client.post("/auth/login", data={"username": username, "password": password})


def bearer(token: str) -> dict:
    return {"Authorization": f"Bearer {token}"}


def begin(client, headers: dict, password: str = PASSWORD):
    """The set-up's first step for a signed-in caller, who proves the password."""
    return client.post("/auth/authenticator/begin", json={"current_password": password}, headers=headers)


def turn_on(client, headers: dict, clock) -> tuple[pyotp.TOTP, list[str]]:
    """Set up an authenticator for the caller of ``headers``; it and the
    recovery codes the set-up ends with. The confirming code's step is used up,
    so the next sign-in needs clock.tick() first."""
    r = begin(client, headers)
    assert r.status_code == 200, r.text
    totp = pyotp.TOTP(r.json()["secret"])
    r = client.post("/auth/authenticator/confirm", json={"code": totp.at(clock.now)}, headers=headers)
    assert r.status_code == 200, r.text
    return totp, r.json()["recovery_codes"]


def challenge(client, username="alice") -> str:
    r = password_step(client, username)
    assert r.status_code in (401, 403), r.text
    return r.json()["challenge"]


def code_step(client, token: str, code: str):
    return client.post("/auth/login/code", json={"challenge": token, "code": code})


@pytest.fixture
def guard_on(monkeypatch):
    """The per-account budgets counting (the suite runs with the guard off)."""
    monkeypatch.setattr(settings, "abuse_guard_enabled", True)
    monkeypatch.setattr(security, "_ACCOUNT_CEILING_PENALTY_SECONDS", 0)
    security._login_failures_by_key.clear()
    security._login_failures_by_account.clear()
    yield
    security._login_failures_by_key.clear()
    security._login_failures_by_account.clear()


@pytest.fixture
def armed(client, clock) -> tuple[pyotp.TOTP, list[str]]:
    """alice, with an authenticator on; its TOTP and recovery codes. The clock
    is already past the confirming code's step."""
    register(client, "alice")
    totp, codes = turn_on(client, login(client, "alice"), clock)
    clock.tick()
    return totp, codes


def user_id(username: str = "alice") -> int:
    with SessionLocal() as db:
        return db.query(User.id).filter(User.username == username).scalar()


def set_columns(uid: int, **columns) -> None:
    with SessionLocal() as db:
        user = db.get(User, uid)
        for name, value in columns.items():
            setattr(user, name, value)
        db.commit()


def signed_in(client, totp: pyotp.TOTP, clock, *, username: str = "alice") -> dict:
    """Both steps with the clock's current code; the caller ticks before reusing it."""
    r = code_step(client, challenge(client, username), totp.at(clock.now))
    assert r.status_code == 200, r.text
    return bearer(r.json()["access_token"])
