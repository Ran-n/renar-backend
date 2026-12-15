#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/08/18 00:00:00.000000
Revised: 2026/12/10 22:01:37.268179

Retry/backoff behavior of tmdb_get against transient TMDB failures (429s,
5xx, network errors) — see TODO.md's "Transient TMDB failures
permanently degrade an entry" and tmdb_http.py's tmdb_get docstring.
"""

import httpx
import pytest
from fastapi import HTTPException

from renar_backend import upstream_retry
from renar_backend.config import settings
from renar_backend.tmdb import tmdb_http


class FakeResponse:
    def __init__(self, status_code: int, json_data: dict | None = None, headers: dict | None = None):
        self.status_code = status_code
        self._json = json_data or {}
        self.headers = headers or {}

    def json(self):
        return self._json


@pytest.fixture(autouse=True)
def _tmdb_key(monkeypatch):
    monkeypatch.setattr(settings, "tmdb_api_key", "test-key")


@pytest.fixture(autouse=True)
def _no_real_sleep(monkeypatch):
    """Retries are exercised for real, but must not actually wait — records
    the delays instead so a test can assert backoff/Retry-After behavior."""
    delays: list[float] = []
    monkeypatch.setattr(upstream_retry.time, "sleep", lambda s: delays.append(s))
    return delays


def _queue(monkeypatch, responses: list):
    calls = {"n": 0}

    def fake_get(url, **kw):
        item = responses[min(calls["n"], len(responses) - 1)]
        calls["n"] += 1
        if isinstance(item, Exception):
            raise item
        return item

    monkeypatch.setattr(tmdb_http.http_client, "get", fake_get)
    return calls


def test_retries_on_429_then_succeeds(monkeypatch, _no_real_sleep):
    calls = _queue(monkeypatch, [FakeResponse(429), FakeResponse(200, {"ok": True})])
    data = tmdb_http.tmdb_get_uncached("/movie/1")
    assert data == {"ok": True}
    assert calls["n"] == 2
    assert len(_no_real_sleep) == 1


def test_retries_on_5xx_then_succeeds(monkeypatch, _no_real_sleep):
    calls = _queue(monkeypatch, [FakeResponse(503), FakeResponse(200, {"ok": True})])
    data = tmdb_http.tmdb_get_uncached("/movie/1")
    assert data == {"ok": True}
    assert calls["n"] == 2


def test_retries_on_network_error_then_succeeds(monkeypatch, _no_real_sleep):
    calls = _queue(monkeypatch, [httpx.ConnectError("boom"), FakeResponse(200, {"ok": True})])
    data = tmdb_http.tmdb_get_uncached("/movie/1")
    assert data == {"ok": True}
    assert calls["n"] == 2


def test_gives_up_after_max_attempts(monkeypatch, _no_real_sleep):
    calls = _queue(monkeypatch, [FakeResponse(429), FakeResponse(429), FakeResponse(429)])
    with pytest.raises(HTTPException) as exc:
        tmdb_http.tmdb_get_uncached("/movie/1")
    assert exc.value.status_code == 502
    assert calls["n"] == upstream_retry.MAX_ATTEMPTS
    assert len(_no_real_sleep) == upstream_retry.MAX_ATTEMPTS - 1


def test_retries_on_connect_timeout_then_succeeds(monkeypatch, _no_real_sleep):
    calls = _queue(monkeypatch, [httpx.ConnectTimeout("no connection"), FakeResponse(200, {"ok": True})])
    assert tmdb_http.tmdb_get_uncached("/movie/1") == {"ok": True}
    assert calls["n"] == 2
    assert len(_no_real_sleep) == 1


def test_a_read_timeout_is_not_retried(monkeypatch, _no_real_sleep):
    """The request may already have reached TMDB: a live caller waits one timeout, not three."""
    calls = _queue(monkeypatch, [httpx.ReadTimeout("slow answer"), FakeResponse(200, {"ok": True})])
    with pytest.raises(HTTPException) as exc:
        tmdb_http.tmdb_get_uncached("/movie/1")
    assert exc.value.status_code == 502
    assert exc.value.detail == "The film catalog is unavailable"
    assert calls["n"] == 1
    assert _no_real_sleep == []


class _NotJsonResponse(FakeResponse):
    def json(self):
        raise ValueError("Expecting value: line 1 column 1 (char 0)")


def test_a_200_with_a_non_json_body_is_an_upstream_error(monkeypatch, _no_real_sleep, caplog):
    calls = _queue(monkeypatch, [_NotJsonResponse(200)])
    with caplog.at_level("WARNING", logger=tmdb_http.__name__), pytest.raises(HTTPException) as exc:
        tmdb_http.tmdb_get_uncached("/movie/1")
    assert exc.value.status_code == 502
    assert exc.value.detail == "The film catalog is unavailable"
    assert calls["n"] == 1  # a 200 is not retried, whatever its body
    assert "non-JSON body for /movie/1" in caplog.text


def test_does_not_retry_404(monkeypatch, _no_real_sleep):
    calls = _queue(monkeypatch, [FakeResponse(404)])
    with pytest.raises(HTTPException) as exc:
        tmdb_http.tmdb_get_uncached("/movie/1")
    assert exc.value.status_code == 404
    assert calls["n"] == 1
    assert _no_real_sleep == []


def test_does_not_retry_401(monkeypatch, _no_real_sleep):
    calls = _queue(monkeypatch, [FakeResponse(401)])
    with pytest.raises(HTTPException) as exc:
        tmdb_http.tmdb_get_uncached("/movie/1")
    assert exc.value.status_code == 502
    assert calls["n"] == 1
    assert _no_real_sleep == []


def test_honors_retry_after_header_capped(monkeypatch, _no_real_sleep):
    calls = _queue(
        monkeypatch,
        [FakeResponse(429, headers={"Retry-After": "30"}), FakeResponse(200, {"ok": True})],
    )
    tmdb_http.tmdb_get_uncached("/movie/1")
    assert calls["n"] == 2
    assert _no_real_sleep == [upstream_retry.RETRY_AFTER_CAP_SECONDS]
