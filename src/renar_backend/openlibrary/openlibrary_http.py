#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 05:41:49.117504
Revised: 2026/12/14 04:44:28.830158

HTTP layer for Open Library (item 73), mirroring tmdb/tmdb_http.py: one
pooled client, the shared retry policy (upstream_retry.py), a 6-hour
in-memory cache of successful JSON answers, and one error for every way
Open Library can fail, so a caller never mistakes an outage for "no
results". Open Library needs no key; it asks API clients to send an
identifying User-Agent (media/user_agent.py).
"""

import json
import logging
from collections.abc import Callable

import httpx

from ..http_body import JSON_MAX_BYTES, BodyTooLarge, read_capped
from ..media.http_cache import TTLCache
from ..media.user_agent import renar_user_agent
from ..upstream_retry import send_with_retries

_log = logging.getLogger(__name__)

OPENLIBRARY_BASE = "https://openlibrary.org"
COVERS_BASE = "https://covers.openlibrary.org/b/id"

CACHE_TTL_SECONDS = 6 * 60 * 60
CACHE_MAX_ENTRIES = 1024
_cache = TTLCache(ttl_seconds=CACHE_TTL_SECONDS, max_entries=CACHE_MAX_ENTRIES)

# Redirects are followed: /isbn/... answers 302 to the edition, and covers
# redirect to archive.org.
http_client = httpx.Client(
    timeout=15,
    follow_redirects=True,
    limits=httpx.Limits(max_connections=20, max_keepalive_connections=10),
)
# Covers get their own, larger pool, as TMDB's images do: a grid of covers
# must not queue the JSON calls behind it.
image_http_client = httpx.Client(
    timeout=15,
    follow_redirects=True,
    limits=httpx.Limits(max_connections=40, max_keepalive_connections=20),
)


class OpenLibraryUnavailable(Exception):
    """Open Library could not be reached, timed out, or answered with an error."""


class OpenLibraryNotFound(Exception):
    """Open Library answered 404: it has no such work, edition or cover."""


def _retrying(attempt: Callable[[], httpx.Response], path: str) -> httpx.Response:
    """``attempt`` under the shared retry policy; a connection failure after the last try is OpenLibraryUnavailable."""
    try:
        return send_with_retries(attempt, service="Open Library", path=path, log=_log)
    except httpx.HTTPError as exc:  # connection failures after the last attempt, or a timeout
        _log.warning("Open Library unreachable for %s: %r", path, exc)
        raise OpenLibraryUnavailable(path) from exc


def _open(client: httpx.Client, url: str, params: dict | None, *, path: str) -> httpx.Response:
    """A streamed GET: the body is left unread for the caller. A response that isn't
    a 200 is closed here, so a retry or an error never holds a connection."""
    headers = {"User-Agent": renar_user_agent()}

    def attempt() -> httpx.Response:
        resp = client.send(client.build_request("GET", url, params=params, headers=headers), stream=True)
        if resp.status_code != 200:
            resp.close()
        return resp

    return _retrying(attempt, path)


def _checked(resp: httpx.Response, path: str) -> httpx.Response:
    """The response when it is a 200; the matching error otherwise."""
    if resp.status_code == 404:
        raise OpenLibraryNotFound(path)
    if resp.status_code != 200:
        _log.warning("Open Library answered %s for %s", resp.status_code, path)
        raise OpenLibraryUnavailable(path)
    return resp


def _json_body(resp: httpx.Response, path: str) -> dict:
    """The JSON object in a 200 ``resp``, read up to JSON_MAX_BYTES. A body past
    the limit, cut off, not JSON or not an object is OpenLibraryUnavailable."""
    try:
        body = read_capped(resp, JSON_MAX_BYTES)
    except BodyTooLarge as exc:
        _log.warning("Open Library sent a body over %d bytes for %s", JSON_MAX_BYTES, path)
        raise OpenLibraryUnavailable(path) from exc
    except httpx.HTTPError as exc:  # the body cut off mid-read
        _log.warning("Open Library body cut off for %s: %r", path, exc)
        raise OpenLibraryUnavailable(path) from exc
    finally:
        resp.close()
    try:
        data = json.loads(body)
    except ValueError as exc:
        _log.warning("Open Library sent a non-JSON body for %s", path)
        raise OpenLibraryUnavailable(path) from exc
    if not isinstance(data, dict):
        _log.warning("Open Library sent a JSON %s, not an object, for %s", type(data).__name__, path)
        raise OpenLibraryUnavailable(path)
    return data


def openlibrary_get(path: str, params: dict | None = None, *, cache: bool = True) -> dict:
    """An Open Library JSON GET of ``path`` (from the site root), cached
    unless ``cache`` is False (a caller keeping its own, smaller copy)."""
    params = dict(params or {})
    cache_key = (path, tuple(sorted(params.items())))
    hit = _cache.get(cache_key) if cache else None
    if hit is not None:
        return hit
    resp = _checked(_open(http_client, f"{OPENLIBRARY_BASE}{path}", params, path=path), path)
    data = _json_body(resp, path)
    if cache:
        _cache.put(cache_key, data)
    return data


def cover_bytes(cover_id: int, size: str) -> bytes:
    """One cover image. ``default=false`` makes a missing cover a 404 instead
    of a blank 1x1 image. BodyTooLarge past IMAGE_MAX_BYTES; the rest is not read."""
    path = f"/{cover_id}-{size}.jpg"
    resp = _open(image_http_client, f"{COVERS_BASE}{path}", {"default": "false"}, path=f"cover {path}")
    try:
        _checked(resp, f"cover {path}")
        return read_capped(resp)
    except httpx.HTTPError as exc:  # the body cut off mid-read: as an unreachable service
        _log.warning("Open Library cover %s cut off: %r", path, exc)
        raise OpenLibraryUnavailable(path) from exc
    finally:
        resp.close()
