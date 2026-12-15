#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 03:01:03.856094
Revised: 2026/12/14 03:43:42.912193

Behind a trusted TLS proxy the request's scheme is the browser's https, so an
admin POST from the https site passes the Origin check and the admin cookie is
Secure (users/security.py request_scheme, routers/admin/login.py)."""

from types import SimpleNamespace

import pytest
from fastapi import FastAPI, Response
from fastapi.testclient import TestClient
from starlette.requests import Request

from renar_backend.routers.admin import login
from renar_backend.users import security
from renar_backend.users.security import OriginCheckMiddleware, request_scheme

pytestmark = pytest.mark.regression

PROXY_PEER = "198.51.100.7"


@pytest.fixture
def trusted_proxy(monkeypatch):
    monkeypatch.setattr(security.site_settings, "snapshot", lambda: SimpleNamespace(trust_proxy_headers=True))
    monkeypatch.setattr(security, "is_trusted_proxy", lambda peer: peer == PROXY_PEER)


def _app(peer: str = PROXY_PEER) -> TestClient:
    app = FastAPI()
    app.add_middleware(OriginCheckMiddleware)

    @app.post("/admin/ping")
    def ping():
        return {"ok": True}

    return TestClient(app, client=(peer, 50000))


def _request(headers: dict[bytes, bytes], peer: str = PROXY_PEER) -> Request:
    scope = {
        "type": "http",
        "method": "POST",
        "scheme": "http",
        "path": "/admin/login",
        "query_string": b"",
        "server": ("testserver", 80),
        "client": (peer, 50000),
        "headers": [(b"host", b"testserver"), *headers.items()],
    }
    return Request(scope)


def test_an_https_admin_post_behind_a_trusted_proxy_passes_the_origin_check(trusted_proxy):
    """Regression: the self origin used the server's http scheme, so every admin
    POST from the proxied https site was refused as cross-origin."""
    client = _app()
    r = client.post("/admin/ping", headers={"Origin": "https://testserver", "X-Forwarded-Proto": "https"})
    assert r.status_code == 200


def test_forwarded_proto_is_ignored_without_the_setting(monkeypatch):
    monkeypatch.setattr(security.site_settings, "snapshot", lambda: SimpleNamespace(trust_proxy_headers=False))
    monkeypatch.setattr(security, "is_trusted_proxy", lambda peer: True)
    r = _app().post("/admin/ping", headers={"Origin": "https://testserver", "X-Forwarded-Proto": "https"})
    assert r.status_code == 403


def test_forwarded_proto_from_an_untrusted_peer_is_ignored(trusted_proxy):
    r = _app(peer="203.0.113.9").post(
        "/admin/ping", headers={"Origin": "https://testserver", "X-Forwarded-Proto": "https"}
    )
    assert r.status_code == 403
    assert request_scheme(_request({b"x-forwarded-proto": b"https"}, peer="203.0.113.9")) == "http"


def test_the_scheme_is_the_rightmost_forwarded_one_and_only_http_or_https(trusted_proxy):
    assert request_scheme(_request({b"x-forwarded-proto": b"http, https"})) == "https"
    assert request_scheme(_request({b"x-forwarded-proto": b"ftp"})) == "http"
    assert request_scheme(_request({})) == "http"


def test_the_session_cookie_is_secure_behind_a_trusted_https_proxy(trusted_proxy):
    response = Response()
    login.set_session_cookie(response, _request({b"x-forwarded-proto": b"https"}), "token")
    assert "secure" in response.headers["set-cookie"].lower()
