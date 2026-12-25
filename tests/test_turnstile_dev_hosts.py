#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/25 19:42:35.590185
Revised: 2026/12/25 19:50:21.244938

The dev pair of Turnstile keys answers only a request from this machine to a
listed dev host name: the name alone is the caller's to write.
"""

import re

import pytest
from fastapi.testclient import TestClient

from renar_backend import site_settings
from renar_backend.config import settings
from renar_backend.database import SessionLocal
from renar_backend.main import app
from renar_backend.users import turnstile

pytestmark = pytest.mark.regression

DEV_HOST = "api.dev.example"


@pytest.fixture
def asked(monkeypatch) -> list[str]:
    """Turnstile on, with both pairs of keys; the secrets it was asked with."""
    for pair in ("prod", "dev"):
        monkeypatch.setattr(settings, f"{pair}_turnstile_site_key", f"{pair}-site")
        monkeypatch.setattr(settings, f"{pair}_turnstile_secret_key", f"{pair}-secret")
    with SessionLocal() as db:
        row = site_settings.get_site_settings(db)
        row.turnstile_enabled, row.turnstile_dev_hostnames = True, [DEV_HOST]
        db.commit()
    secrets: list[str] = []

    class _Passed:
        def raise_for_status(self):
            pass

        def json(self):
            return {"success": True}

    monkeypatch.setattr(
        turnstile.http_client, "post", lambda url, data, **_kw: secrets.append(data["secret"]) or _Passed()
    )
    return secrets


@pytest.mark.parametrize(
    ("peer", "host", "pair"),
    [
        ("127.0.0.1", DEV_HOST, "dev"),
        ("::1", DEV_HOST, "dev"),
        ("127.0.0.1", "api.example", "prod"),
        ("203.0.113.9", DEV_HOST, "prod"),
    ],
)
def test_the_dev_keys_need_a_caller_on_this_machine(asked, peer, host, pair):
    client = TestClient(app, base_url=f"http://{host}", client=(peer, 50000))

    assert client.get("/auth/registration-status").json()["turnstile_site_key"] == f"{pair}-site"
    session = client.post("/auth/turnstile-session").json()
    assert session["site_key"] == f"{pair}-site"
    page = client.get(f"/auth/turnstile-widget/{session['session_id']}").text
    assert re.search(r'data-sitekey="([^"]+)"', page).group(1) == f"{pair}-site"
    account = {"username": "alice", "email": "alice@example.com", "password": "password123"}
    r = client.post("/auth/register", json=account | {"accepts_terms": True, "turnstile_token": "solved"})
    assert (r.status_code, asked) == (201, [f"{pair}-secret"])
