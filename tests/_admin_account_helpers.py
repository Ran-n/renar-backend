#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/30 23:19:29.269217
Revised: 2026/12/10 03:56:46.495205

Shared helpers for the tests that sign in to the admin panel with a renar
account: a controllable clock, the sign-in and enrolment round trips, and
the ``ada`` account granted ``admin``.
"""

import re
import time
import types

import pyotp
import pytest
from conftest import PASSWORD, register

from renar_backend.database import SessionLocal
from renar_backend.models import AdminRole, Strike
from renar_backend.users import admin_accounts, admin_session, authenticator

_CODE_RE = re.compile(r"<span>([a-z2-9]{4}-[a-z2-9]{4}-[a-z2-9]{4})</span>")
_SECRET_RE = re.compile(r'<div class="secret">([A-Z2-7]+)</div>')


class Clock:
    """Mid-step and a few minutes in the past (pyjwt refuses an iat ahead of
    its own clock); ``tick`` moves on one TOTP step."""

    def __init__(self):
        self.now = (int(time.time()) // 30) * 30 - 285

    def time(self) -> float:
        return self.now

    def tick(self) -> None:
        self.now += 30


@pytest.fixture
def clock(monkeypatch, tmp_path):
    c = Clock()
    fake = types.SimpleNamespace(time=c.time)
    monkeypatch.setattr(admin_session, "time", fake)
    monkeypatch.setattr(authenticator, "time", fake)
    monkeypatch.setattr(admin_accounts.settings, "admin_key_file", str(tmp_path / "admin.key"))
    return c


@pytest.fixture
def ada(client, clock):
    """An account granted ``admin``, not enrolled yet."""
    user = register(client, "ada")
    grant("ada")
    return user


def grant(username: str, role: AdminRole = AdminRole.admin) -> None:
    with SessionLocal() as db:
        admin_accounts.grant(db, username, role)


def sign_in(client, username="ada", password=PASSWORD, *, code=""):
    """Both sign-in steps: the password, then ``code`` when the password step
    asks for it. Returns the last step's response."""
    r = client.post("/admin/login", data={"username": username, "password": password}, follow_redirects=False)
    if r.status_code != 303 or not r.headers["location"].startswith("/admin/login/code"):
        return r
    return client.post("/admin/login/code", data={"code": code}, follow_redirects=False)


def enrol(client, clock) -> tuple[pyotp.TOTP, list[str]]:
    """Sign in without a code and set up the authenticator; returns it and
    the recovery codes the set-up ends with."""
    assert sign_in(client).headers["location"] == "/admin/enrol"
    secret = _SECRET_RE.search(client.get("/admin/enrol").text).group(1)
    totp = pyotp.TOTP(secret)
    r = client.post("/admin/enrol", data={"code": totp.at(clock.now)}, follow_redirects=False)
    assert r.status_code == 200 and "I saved them" in r.text
    return totp, recovery_codes(r.text)


def recovery_codes(page: str) -> list[str]:
    return _CODE_RE.findall(page)


def strikes() -> int:
    with SessionLocal() as db:
        return db.query(Strike).count()
