#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/07/10 18:19:17.357680
Revised: 2026/12/15 10:20:12.516413

HTTP layer for TMDB: pooled client, auth, and the short-lived in-memory
cache. Lives below the router so the notifier and tmdb_store can call TMDB
without importing router modules (no import cycles).

Read-only TMDB responses are cached in memory (6h TTL) to keep the Explore
feeds and season lists fast and to stay well inside rate limits. Trending/
popular/search results don't meaningfully change within a day on TMDB's
side, so a short TTL only bought staleness protection nobody needed while
forcing a live round trip on every first request after an idle spell.
Longer-lived persistence for tracked titles is tmdb_store's job.
"""

import logging

import httpx
from fastapi import HTTPException, status

from ..config import settings
from ..constants import FILM_CATALOG_NOT_CONFIGURED, FILM_CATALOG_UNAVAILABLE
from ..media.http_cache import TTLCache
from ..upstream_retry import send_with_retries

_log = logging.getLogger(__name__)

TMDB_BASE = "https://api.themoviedb.org/3"
IMAGE_BASE = "https://image.tmdb.org/t/p"
POSTER_BASE = f"{IMAGE_BASE}/w500"
BACKDROP_BASE = f"{IMAGE_BASE}/w780"

# our media_type -> TMDB path segment
TMDB_KIND = {"film": "movie", "tv_show": "tv"}

CACHE_TTL_SECONDS = 6 * 60 * 60
CACHE_MAX_ENTRIES = 2048  # ~a few MB worst case; entries are small JSON dicts
_cache = TTLCache(ttl_seconds=CACHE_TTL_SECONDS, max_entries=CACHE_MAX_ENTRIES)

# one pooled client: reusing connections to TMDB saves a TLS handshake per call
http_client = httpx.Client(
    timeout=15,
    limits=httpx.Limits(max_connections=20, max_keepalive_connections=10),
)

# Separate, much larger pool for image traffic: the /images/ routes and the
# custom poster download (routers/_picture_sources.py). A single
# Explore/home screen render can fire off dozens of poster/backdrop/still
# fetches at once (a grid, several carousels, a cast row). Sharing
# http_client's 20-connection limit meant that burst alone could exhaust the
# pool, so requests past the limit queued for a slot and sometimes hit the
# 15s timeout outright — surfacing as a poster that never loads until the
# view is rebuilt (Flet's Image doesn't retry a failed fetch on its own).
# Splitting the pool also stops an image burst from starving unrelated JSON
# calls (search/trending/details) that shared the same 20 connections.
image_http_client = httpx.Client(
    timeout=15,
    limits=httpx.Limits(max_connections=100, max_keepalive_connections=30),
)


def _unreachable(exc: httpx.HTTPError) -> HTTPException:
    _log.warning("TMDB unreachable: %s", exc)
    return HTTPException(status_code=status.HTTP_502_BAD_GATEWAY, detail=FILM_CATALOG_UNAVAILABLE)


def _get(path: str, params: dict, headers: dict) -> httpx.Response:
    """One TMDB GET, retried per upstream_retry.py. Returns the last response
    (even a failing one, for the caller to map), or raises 502 when TMDB can't
    be reached at all."""
    try:
        return send_with_retries(
            lambda: http_client.get(f"{TMDB_BASE}{path}", params=params, headers=headers),
            service="TMDB",
            path=path,
            log=_log,
        )
    except httpx.HTTPError as exc:  # connection failures after the last attempt, or a timeout
        raise _unreachable(exc) from exc


def _require_api_key() -> None:
    if not settings.tmdb_api_key:
        _log.error("the film catalog has no API key: set TMDB_API_KEY in the backend .env")
        raise HTTPException(status_code=status.HTTP_503_SERVICE_UNAVAILABLE, detail=FILM_CATALOG_NOT_CONFIGURED)


def _fetch_json(path: str, params: dict) -> dict:
    """One TMDB request with its failures mapped to HTTP errors. A v3 key is
    added to `params` in place; a v4 token goes in the Authorization header."""
    headers = {}
    # v4 read access tokens are JWTs sent as Bearer; v3 keys go in the query string
    if settings.tmdb_api_key.startswith("eyJ"):
        headers["Authorization"] = f"Bearer {settings.tmdb_api_key}"
    else:
        params["api_key"] = settings.tmdb_api_key

    resp = _get(path, params, headers)
    if resp.status_code == 401:
        _log.error("the film catalog rejected the API key (HTTP 401 for %s)", path)
        raise HTTPException(status_code=status.HTTP_502_BAD_GATEWAY, detail=FILM_CATALOG_UNAVAILABLE)
    if resp.status_code == 404:
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Not found")
    if resp.status_code != 200:
        _log.warning("the film catalog answered HTTP %s for %s", resp.status_code, path)
        raise HTTPException(status_code=status.HTTP_502_BAD_GATEWAY, detail=FILM_CATALOG_UNAVAILABLE)

    try:
        body = resp.json()
    except ValueError as exc:  # a 200 whose body isn't JSON is still an upstream failure
        _log.warning("TMDB sent a non-JSON body for %s", path)
        raise HTTPException(status_code=status.HTTP_502_BAD_GATEWAY, detail=FILM_CATALOG_UNAVAILABLE) from exc
    if not isinstance(body, dict):  # every TMDB answer is an object; a list or a null is a broken one
        _log.warning("TMDB sent a JSON %s, not an object, for %s", type(body).__name__, path)
        raise HTTPException(status_code=status.HTTP_502_BAD_GATEWAY, detail=FILM_CATALOG_UNAVAILABLE)
    return body


def tmdb_get(path: str, params: dict | None = None) -> dict:
    """A cached TMDB GET: a hit is served from the in-memory cache, a miss is
    fetched and kept."""
    _require_api_key()
    params = dict(params or {})
    cache_key = (path, tuple(sorted(params.items())))
    hit = _cache.get(cache_key)
    if hit is not None:
        return hit
    data = _fetch_json(path, params)
    _cache.put(cache_key, data)
    return data


def tmdb_get_uncached(path: str, params: dict | None = None) -> dict:
    """A TMDB GET that neither reads nor writes the cache, for data that must
    be current."""
    _require_api_key()
    return _fetch_json(path, dict(params or {}))
