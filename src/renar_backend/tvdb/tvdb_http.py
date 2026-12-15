#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/08/18 00:00:00.000000
Revised: 2026/12/15 01:02:54.249054

HTTP layer for TheTVDB v4 API: auth + pooled client, mirroring tmdb_http.py.
No in-memory cache here (unlike tmdb_http.py) — this is only ever hit once
per show per import/retry attempt, nowhere near TMDB's read volume from
Explore/Search/season browsing.

Transient failures are retried with the same policy as TMDB
(upstream_retry.py). Logins are single-flight: concurrent import workers
share one login rather than each sending their own, and a failed login
isn't repeated for a minute.
"""

import logging
import threading
import time

import httpx

from ..config import settings
from ..upstream_retry import send_with_retries

_log = logging.getLogger(__name__)

TVDB_BASE = "https://api4.thetvdb.com/v4"

http_client = httpx.Client(timeout=15)

_token: str | None = None
_token_expiry: float = 0.0
_state_lock = threading.Lock()  # guards the token and the failure time: held only for a read or a write
_login_lock = threading.Lock()  # one login at a time, held across its retries; the others wait and reuse it
_LOGIN_RETRY_SECONDS = 60.0  # after a failed login, don't ask again for this long
_login_failed_until: float = 0.0


def _usable_token(rejected: str | None) -> str | None:
    with _state_lock:
        if _token and _token != rejected and _token_expiry > time.time():
            return _token
    return None


def _login_recently_failed() -> bool:
    with _state_lock:
        return time.time() < _login_failed_until


def _login(*, rejected: str | None = None) -> str | None:
    """A valid token, logging in when there isn't one. Tokens are valid ~1
    month so we cache ours. ``rejected`` is the token TVDB just refused: when
    another thread has already replaced it, that newer token is returned
    rather than logging in again. Returns None (never raises) when
    tvdb_api_key isn't configured, or the login failed recently — TVDB is
    optional and every caller here treats "no token" the same as "TVDB has
    nothing to offer right now". A caller with a usable token never waits for
    a login in progress."""
    if not settings.tvdb_api_key:
        return None
    usable = _usable_token(rejected)
    if usable is not None or _login_recently_failed():
        return usable
    with _login_lock:
        usable = _usable_token(rejected)  # another thread logged in while this one waited
        if usable is not None or _login_recently_failed():
            return usable
        return _fetch_token()


def _fetch_token() -> str | None:
    global _token, _token_expiry, _login_failed_until
    try:
        resp = send_with_retries(
            lambda: http_client.post(f"{TVDB_BASE}/login", json={"apikey": settings.tvdb_api_key}),
            service="TheTVDB",
            path="/login",
            log=_log,
        )
        resp.raise_for_status()
        token = resp.json()["data"]["token"]
    except Exception:
        with _state_lock:
            _login_failed_until = time.time() + _LOGIN_RETRY_SECONDS
        _log.warning("TheTVDB login failed; next attempt in %d s", _LOGIN_RETRY_SECONDS, exc_info=True)
        return None
    with _state_lock:
        _token = token
        _token_expiry = time.time() + 20 * 24 * 3600
    return token


def _get(path: str, params: dict | None, token: str) -> httpx.Response:
    return send_with_retries(
        lambda: http_client.get(f"{TVDB_BASE}{path}", params=params, headers={"Authorization": f"Bearer {token}"}),
        service="TheTVDB",
        path=path,
        log=_log,
    )


def tvdb_get(path: str, params: dict | None = None) -> dict | None:
    """GET a TheTVDB v4 path, returning its `data` payload, or None if TVDB
    isn't configured, login fails, or the request itself fails/404s.

    Deliberately best-effort, unlike tmdb_get: every caller here treats a
    miss as "fall through to the next thing" (TMDB stays the primary
    catalog), never as an error worth surfacing to a user.
    """
    token = _login()
    if not token:
        return None
    try:
        resp = _get(path, params, token)
        if resp.status_code == 401:
            token = _login(rejected=token)
            if not token:
                return None
            resp = _get(path, params, token)
        if resp.status_code != 200:
            _log.warning("TheTVDB answered %d for %s", resp.status_code, path)
            return None
        body = resp.json()
        data = body.get("data") if isinstance(body, dict) else None
        if not isinstance(data, dict):
            _log.warning("TheTVDB answered %s with no data record", path)
            return None
        return data
    except Exception:
        _log.warning("TheTVDB request failed for %s", path, exc_info=True)
        return None
