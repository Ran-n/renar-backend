#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/08/18 00:00:00.000000
Revised: 2026/12/01 10:28:28.733110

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
_login_lock = threading.Lock()
_LOGIN_RETRY_SECONDS = 60.0  # after a failed login, don't ask again for this long
_login_failed_until: float = 0.0


def _login(*, rejected: str | None = None) -> str | None:
    """A valid token, logging in when there isn't one. Tokens are valid ~1
    month so we cache ours. ``rejected`` is the token TVDB just refused: when
    another thread has already replaced it, that newer token is returned
    rather than logging in again. Returns None (never raises) when
    tvdb_api_key isn't configured, or the login failed recently — TVDB is
    optional and every caller here treats "no token" the same as "TVDB has
    nothing to offer right now"."""
    if not settings.tvdb_api_key:
        return None
    with _login_lock:
        now = time.time()
        if _token and _token != rejected and _token_expiry > now:
            return _token
        if now < _login_failed_until:
            return None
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
        _token = resp.json()["data"]["token"]
        _token_expiry = time.time() + 20 * 24 * 3600
        return _token
    except Exception:
        _login_failed_until = time.time() + _LOGIN_RETRY_SECONDS
        _log.warning("TheTVDB login failed; next attempt in %d s", _LOGIN_RETRY_SECONDS, exc_info=True)
        return None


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
        return resp.json().get("data")
    except Exception:
        _log.warning("TheTVDB request failed for %s", path, exc_info=True)
        return None
