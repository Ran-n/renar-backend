#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/08/27 11:17:50.133869
Revised: 2026/12/24 20:21:42.329098

HTTP layer for TheTVDB v4 (tvdb_http.py) — previously the lowest-coverage
module in the backend (35%, per TODO.md's Testing entry). Covers
login caching/rejected-token refresh, single-flight and failure TTL, the
401-triggers-relogin-then-retry path, and
every "TVDB has nothing to offer" fallback (unconfigured, login failure,
non-200 response, network error) that every caller here treats as a plain
None rather than an error worth surfacing.
"""

import logging
import threading

import httpx
import pytest
from _waits import PATIENCE_S

from renar_backend import upstream_retry
from renar_backend.config import settings
from renar_backend.tvdb import tvdb_http

# what the fake TVDB login answers on its second try
_RETRIED_LOGIN = "tok-retry"


class FakeResponse:
    def __init__(self, status_code: int, json_data: dict | None = None):
        self.status_code = status_code
        self._json = json_data or {}
        self.headers = {}

    def json(self):
        return self._json

    def raise_for_status(self):
        if self.status_code >= 400:
            raise httpx.HTTPStatusError("error", request=None, response=self)


@pytest.fixture(autouse=True)
def _reset_token_cache():
    tvdb_http._token = None
    tvdb_http._token_expiry = 0.0
    tvdb_http._login_failed_until = 0.0
    yield
    tvdb_http._token = None
    tvdb_http._token_expiry = 0.0
    tvdb_http._login_failed_until = 0.0


@pytest.fixture(autouse=True)
def _no_real_sleep(monkeypatch):
    monkeypatch.setattr(upstream_retry.time, "sleep", lambda s: None)


@pytest.fixture(autouse=True)
def _tvdb_key(monkeypatch):
    monkeypatch.setattr(settings, "tvdb_api_key", "test-key")


def test_login_returns_none_when_api_key_unset(monkeypatch):
    monkeypatch.setattr(settings, "tvdb_api_key", "")
    assert tvdb_http._login() is None


def test_login_caches_token_across_calls(monkeypatch):
    calls = {"n": 0}

    def fake_post(url, **kw):
        calls["n"] += 1
        return FakeResponse(200, {"data": {"token": "tok1"}})

    monkeypatch.setattr(tvdb_http.http_client, "post", fake_post)
    assert tvdb_http._login() == "tok1"
    assert tvdb_http._login() == "tok1"
    assert calls["n"] == 1  # second call served from cache, no second POST


def test_login_replaces_a_token_that_was_rejected(monkeypatch):
    tokens = iter(["tok1", "tok2"])

    def fake_post(url, **kw):
        return FakeResponse(200, {"data": {"token": next(tokens)}})

    monkeypatch.setattr(tvdb_http.http_client, "post", fake_post)
    assert tvdb_http._login() == "tok1"
    assert tvdb_http._login(rejected="tok1") == "tok2"


def test_login_keeps_a_token_another_thread_already_replaced(monkeypatch):
    """A 401 for an old token must not log in again when a newer one is in place."""
    posts = []
    monkeypatch.setattr(tvdb_http.http_client, "post", lambda url, **kw: posts.append(url) or FakeResponse(500))
    tvdb_http._token, tvdb_http._token_expiry = "tok2", 1e12
    assert tvdb_http._login(rejected="tok1") == "tok2"
    assert posts == []


def test_login_returns_none_on_request_failure(monkeypatch):
    def fake_post(url, **kw):
        raise httpx.ConnectError("down")

    monkeypatch.setattr(tvdb_http.http_client, "post", fake_post)
    assert tvdb_http._login() is None


def test_a_failed_login_is_not_repeated_within_the_failure_ttl(monkeypatch, caplog):
    posts = []

    def failing_post(url, **kw):
        posts.append(url)
        raise httpx.ConnectError("down")

    monkeypatch.setattr(tvdb_http.http_client, "post", failing_post)
    with caplog.at_level(logging.WARNING, logger=tvdb_http.__name__):
        for _ in range(20):
            assert tvdb_http._login() is None
    assert len(posts) == upstream_retry.MAX_ATTEMPTS  # one login = all its retries
    assert "next attempt in 60 s" in caplog.text

    tvdb_http._login_failed_until = 0.0  # the TTL has run out
    assert tvdb_http._login() is None
    assert len(posts) == 2 * upstream_retry.MAX_ATTEMPTS


def test_concurrent_logins_share_one_request(monkeypatch):
    posts = []

    def slow_post(url, **kw):
        posts.append(url)
        threading.Event().wait(0.05)  # hold the login open so the others arrive while it runs
        return FakeResponse(200, {"data": {"token": "tok1"}})

    monkeypatch.setattr(tvdb_http.http_client, "post", slow_post)
    results = []
    workers = [threading.Thread(target=lambda: results.append(tvdb_http._login())) for _ in range(8)]
    for worker in workers:
        worker.start()
    for worker in workers:
        worker.join()
    assert results == ["tok1"] * 8
    assert len(posts) == 1


def test_a_login_made_while_this_caller_waited_for_the_lock_is_reused(monkeypatch):
    """The double check under the login lock, made deterministic: no token before
    the lock, one by the time it is held (another thread logged in meanwhile)."""
    seen = iter([None, "tok2"])
    monkeypatch.setattr(tvdb_http, "_usable_token", lambda rejected: next(seen))

    def no_login():
        raise AssertionError("a token was there once the lock was held: no second login")

    monkeypatch.setattr(tvdb_http, "_fetch_token", no_login)
    assert tvdb_http._login() == "tok2"


def test_a_caller_with_a_usable_token_does_not_wait_for_a_login_in_progress(monkeypatch):
    """Regression: every caller queued behind the login lock, held for the whole
    login with its retries, even when its own token was already good."""
    tvdb_http._token, tvdb_http._token_expiry = "tok1", 1e12
    results: list[str | None] = []
    worker = threading.Thread(target=lambda: results.append(tvdb_http._login()))
    tvdb_http._login_lock.acquire()  # a login is in progress
    try:
        worker.start()
        worker.join(timeout=PATIENCE_S)
        assert results == ["tok1"]
    finally:
        tvdb_http._login_lock.release()
        worker.join()


def test_tvdb_get_returns_none_when_not_configured(monkeypatch):
    monkeypatch.setattr(settings, "tvdb_api_key", "")
    assert tvdb_http.tvdb_get("/series/1") is None


def test_tvdb_get_returns_none_when_login_fails(monkeypatch):
    monkeypatch.setattr(tvdb_http, "_login", lambda rejected=None: None)
    assert tvdb_http.tvdb_get("/series/1") is None


def test_tvdb_get_happy_path(monkeypatch):
    monkeypatch.setattr(tvdb_http, "_login", lambda rejected=None: "tok1")
    monkeypatch.setattr(tvdb_http.http_client, "get", lambda url, **kw: FakeResponse(200, {"data": {"name": "Dark"}}))
    assert tvdb_http.tvdb_get("/series/1") == {"name": "Dark"}


@pytest.mark.parametrize("body", [[1, 2], {"data": ["a"]}, {"data": "text"}, {"nothing": 1}])
def test_tvdb_get_answers_none_for_a_body_with_no_data_record(monkeypatch, body):
    """Regression: a list or text where the record should be reached the callers' .get()."""
    monkeypatch.setattr(tvdb_http, "_login", lambda rejected=None: "tok1")
    monkeypatch.setattr(tvdb_http.http_client, "get", lambda url, **kw: FakeResponse(200, body))
    assert tvdb_http.tvdb_get("/series/1") is None


def test_tvdb_get_non_200_returns_none_and_logs_a_warning(monkeypatch, caplog):
    monkeypatch.setattr(tvdb_http, "_login", lambda rejected=None: "tok1")
    monkeypatch.setattr(tvdb_http.http_client, "get", lambda url, **kw: FakeResponse(404))
    with caplog.at_level(logging.WARNING, logger=tvdb_http.__name__):
        assert tvdb_http.tvdb_get("/series/1") is None
    assert "TheTVDB answered 404 for /series/1" in caplog.text


def test_tvdb_get_retries_a_503_then_succeeds(monkeypatch):
    monkeypatch.setattr(tvdb_http, "_login", lambda rejected=None: "tok1")
    responses = iter([FakeResponse(503), FakeResponse(200, {"data": {"name": "Dark"}})])
    monkeypatch.setattr(tvdb_http.http_client, "get", lambda url, **kw: next(responses))
    assert tvdb_http.tvdb_get("/series/1") == {"name": "Dark"}


def test_tvdb_get_does_not_retry_a_read_timeout(monkeypatch):
    monkeypatch.setattr(tvdb_http, "_login", lambda rejected=None: "tok1")
    calls = []

    def slow_get(url, **kw):
        calls.append(url)
        raise httpx.ReadTimeout("slow")

    monkeypatch.setattr(tvdb_http.http_client, "get", slow_get)
    assert tvdb_http.tvdb_get("/series/1") is None
    assert len(calls) == 1


def test_tvdb_get_401_relogs_in_and_retries(monkeypatch):
    login_calls = {"n": 0}

    def fake_login(rejected=None):
        login_calls["n"] += 1
        return "tok2" if rejected else "tok1"

    responses = iter([FakeResponse(401), FakeResponse(200, {"data": {"name": "Dark"}})])
    monkeypatch.setattr(tvdb_http, "_login", fake_login)
    monkeypatch.setattr(tvdb_http.http_client, "get", lambda url, **kw: next(responses))

    assert tvdb_http.tvdb_get("/series/1") == {"name": "Dark"}
    assert login_calls["n"] == 2  # initial + relogin after the 401


def test_tvdb_get_401_then_relogin_fails_returns_none(monkeypatch):
    def fake_login(rejected=None):
        return None if rejected else "tok1"

    monkeypatch.setattr(tvdb_http, "_login", fake_login)
    monkeypatch.setattr(tvdb_http.http_client, "get", lambda url, **kw: FakeResponse(401))
    assert tvdb_http.tvdb_get("/series/1") is None


def test_tvdb_get_returns_none_on_request_exception(monkeypatch):
    monkeypatch.setattr(tvdb_http, "_login", lambda rejected=None: "tok1")

    def fake_get(url, **kw):
        raise httpx.ConnectError("down")

    monkeypatch.setattr(tvdb_http.http_client, "get", fake_get)
    assert tvdb_http.tvdb_get("/series/1") is None


def test_a_login_answered_503_is_retried_then_succeeds(monkeypatch):
    """The login used to be one attempt: a blip at TVDB cost the whole minute-long
    failure TTL even though the same retry policy covers every other call."""
    answers = iter([FakeResponse(503), FakeResponse(200, {"data": {"token": _RETRIED_LOGIN}})])
    posts = []

    def fake_post(url, **kw):
        posts.append(url)
        return next(answers)

    monkeypatch.setattr(tvdb_http.http_client, "post", fake_post)
    assert tvdb_http._login() == _RETRIED_LOGIN
    assert len(posts) == 2
    assert tvdb_http._login_failed_until == 0.0


def test_a_login_that_keeps_failing_gives_up_after_all_attempts(monkeypatch, caplog):
    posts = []

    def fake_post(url, **kw):
        posts.append(url)
        return FakeResponse(500)

    monkeypatch.setattr(tvdb_http.http_client, "post", fake_post)
    with caplog.at_level(logging.WARNING, logger=tvdb_http.__name__):
        assert tvdb_http._login() is None
    assert len(posts) == upstream_retry.MAX_ATTEMPTS
    assert "TheTVDB login failed" in caplog.text
