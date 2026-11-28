#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/25 10:12:07.496218
Revised: 2026/11/25 10:25:56.677381

users/request_limits.py: a body over the limit is refused by its declared
length or, chunked, as it arrives; only someone signed in may send the
bigger upload bodies.
"""

import asyncio

import pytest
from conftest import ADMIN_API_TOKEN

from renar_backend.users import request_limits
from renar_backend.users.request_limits import BodyLimitMiddleware


@pytest.fixture(autouse=True)
def small_limits(monkeypatch):
    monkeypatch.setattr(request_limits, "MAX_BODY_BYTES", 2_000)
    monkeypatch.setattr(request_limits, "MAX_UPLOAD_BODY_BYTES", 50_000)


_TOO_BIG = b"x" * 3_000


def _chunks():
    for _ in range(3):
        yield b"x" * 1_000


def test_body_over_the_limit_is_413(client, alice):
    _, headers = alice
    r = client.patch("/auth/profile", content=_TOO_BIG, headers=headers)
    assert (r.status_code, r.json()) == (413, {"detail": "Request body too large"})


def test_chunked_body_over_the_limit_is_413(client):
    r = client.post("/auth/register", content=_chunks(), headers={"content-type": "application/json"})
    assert r.status_code == 413


def test_malformed_length_is_counted_as_it_arrives(client):
    r = client.post("/auth/register", content=b"{}", headers={"content-length": "abc"})
    assert r.status_code == 422  # not refused by size, read and rejected as a body


def test_small_body_passes(client):
    r = client.post("/auth/login", data={"username": "nobody", "password": "x"})
    assert r.status_code == 401


def test_import_upload_needs_a_valid_token(client, alice):
    _, headers = alice
    files = {"file": ("x.zip", _TOO_BIG, "application/zip")}
    assert client.post("/import", files=files).status_code == 413
    assert client.post("/import", files=files, headers={"Authorization": "Bearer nope"}).status_code == 413
    assert client.post("/import", files=files, headers=headers).status_code == 422  # read: not an export


def test_admin_upload_needs_the_session_or_the_api_token(client, admin_enabled):
    path = "/admin/app-releases"
    assert client.post(path, content=_TOO_BIG).status_code == 413
    assert client.post(path, content=_TOO_BIG, headers=admin_enabled).status_code != 413
    bearer = {"Authorization": f"Bearer {ADMIN_API_TOKEN}"}
    assert client.post(path, content=_TOO_BIG, headers=bearer).status_code != 413


def test_other_protocols_pass_untouched():
    seen = []

    async def _app(scope, receive, send):
        seen.append((scope["type"], receive, send))

    asyncio.run(BodyLimitMiddleware(_app)({"type": "lifespan"}, "receive", "send"))
    assert seen == [("lifespan", "receive", "send")]
