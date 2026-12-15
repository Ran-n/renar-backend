#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 05:58:09.661010
Revised: 2026/12/14 04:44:30.972191

HTTP layer for the Wikidata Query Service (item 75), in the shape of
openlibrary/openlibrary_http.py: one client with Renar's identifying
User-Agent (Wikimedia's User-Agent policy requires one), a 10-second
timeout, the shared retry policy, at most two queries in flight (the
service's etiquette), a 6-hour cache of answers, and one error for every
way the service can fail, so an outage never reads as "no adaptations".
"""

import json
import logging
import threading

import httpx

from ..http_body import JSON_MAX_BYTES, BodyTooLarge, read_capped
from ..media.http_cache import TTLCache
from ..media.user_agent import renar_user_agent
from ..upstream_retry import send_with_retries

_log = logging.getLogger(__name__)

SPARQL_URL = "https://query.wikidata.org/sparql"
TIMEOUT_SECONDS = 10
MAX_IN_FLIGHT = 2
# A caller waiting for a query slot gives up after this long: a holder may be
# sleeping through retries, and a request must not wait on it without limit.
# Given up, the wait reads as Wikidata unavailable.
SLOT_WAIT_SECONDS = 15
CACHE_TTL_SECONDS = 6 * 60 * 60
_cache = TTLCache(ttl_seconds=CACHE_TTL_SECONDS, max_entries=512)
_in_flight = threading.BoundedSemaphore(MAX_IN_FLIGHT)

http_client = httpx.Client(timeout=TIMEOUT_SECONDS, limits=httpx.Limits(max_connections=MAX_IN_FLIGHT))


class WikidataUnavailable(Exception):
    """The query service could not be reached, timed out, or answered with an error."""


def _open(query: str, headers: dict) -> httpx.Response:
    """A streamed query GET under the shared retry policy; a non-200 answer is
    closed here, so a retry or an error never holds a connection."""

    def attempt() -> httpx.Response:
        request = http_client.build_request(
            "GET", SPARQL_URL, params={"query": query, "format": "json"}, headers=headers
        )
        resp = http_client.send(request, stream=True)
        if resp.status_code != 200:
            resp.close()
        return resp

    try:
        return send_with_retries(attempt, service="Wikidata", path="/sparql", log=_log)
    except httpx.HTTPError as exc:
        _log.warning("Wikidata unreachable: %r", exc)
        raise WikidataUnavailable from exc


def _body(resp: httpx.Response) -> bytes:
    """The body of a 200 ``resp``, read up to JSON_MAX_BYTES; ``resp`` is closed."""
    try:
        if resp.status_code != 200:
            _log.warning("Wikidata answered %s", resp.status_code)
            raise WikidataUnavailable
        return read_capped(resp, JSON_MAX_BYTES)
    except BodyTooLarge as exc:
        _log.warning("Wikidata sent a body over %d bytes", JSON_MAX_BYTES)
        raise WikidataUnavailable from exc
    except httpx.HTTPError as exc:  # the body cut off mid-read
        _log.warning("Wikidata body cut off: %r", exc)
        raise WikidataUnavailable from exc
    finally:
        resp.close()


def _fetch(query: str) -> bytes:
    """The body of ``query``'s answer, read while holding a query slot."""
    headers = {"User-Agent": renar_user_agent(), "Accept": "application/sparql-results+json"}
    if not _in_flight.acquire(timeout=SLOT_WAIT_SECONDS):
        _log.warning("Wikidata: no query slot free within %ss; giving up", SLOT_WAIT_SECONDS)
        raise WikidataUnavailable
    try:
        return _body(_open(query, headers))
    finally:
        _in_flight.release()


def _bindings(body: bytes) -> list[dict]:
    try:
        bindings = json.loads(body)["results"]["bindings"]
    except (ValueError, KeyError, TypeError) as exc:
        _log.warning("Wikidata sent an answer without results")
        raise WikidataUnavailable from exc
    if not isinstance(bindings, list):
        _log.warning("Wikidata sent results that aren't a list")
        raise WikidataUnavailable
    return bindings


def sparql(query: str) -> list[dict]:
    """The result rows of ``query``, each ``{variable: value}`` (values as text)."""
    hit = _cache.get((query,))
    if hit is not None:
        return hit
    rows = [
        {name: cell.get("value") for name, cell in row.items() if isinstance(cell, dict)}
        for row in _bindings(_fetch(query))
        if isinstance(row, dict)
    ]
    _cache.put((query,), rows)
    return rows
