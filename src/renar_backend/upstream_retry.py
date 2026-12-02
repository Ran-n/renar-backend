#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/29 15:31:36.337752
Revised: 2026/12/01 10:28:42.233501

Retry policy shared by the TMDB and TheTVDB HTTP clients (tmdb_http.py,
tvdb_http.py), so both providers retry the same failures the same way.

A transient failure is retried: 429 and 5xx answers, and connection errors
(the request never reached the server). A read or pool timeout is not: the
request may already have reached the provider, and a live caller would then
wait a full timeout per attempt. Attempts are bounded (3, capped backoff,
capped Retry-After), so a live request stalls a few seconds longer at most.
"""

import logging
import math
import time
from collections.abc import Callable

import httpx

MAX_ATTEMPTS = 3
BACKOFF_BASE_SECONDS = 0.5
RETRY_AFTER_CAP_SECONDS = 8.0
RETRYABLE_STATUS = frozenset({429, 500, 502, 503, 504})
CONNECT_ERRORS = (httpx.ConnectError, httpx.ConnectTimeout)


def _retry_after_seconds(header: str) -> float | None:
    """The Retry-After wait, clamped to [0, RETRY_AFTER_CAP_SECONDS]; None when
    the header isn't a finite number ("nan", "inf", a date), so the caller
    falls back to backoff instead of asking time.sleep for a value it rejects."""
    try:
        seconds = float(header)
    except ValueError:
        return None
    if not math.isfinite(seconds):
        return None
    return min(max(seconds, 0.0), RETRY_AFTER_CAP_SECONDS)


def retry_delay(attempt: int, retry_after_header: str | None) -> float:
    """Seconds to wait before the next attempt (1-indexed `attempt` is the
    one that just failed). Honors the provider's own Retry-After on a 429 when
    it gives one, capped so a single misbehaving response can't stall a live
    request for as long as the provider asks; otherwise exponential backoff."""
    if retry_after_header is not None:
        seconds = _retry_after_seconds(retry_after_header)
        if seconds is not None:
            return seconds
    return BACKOFF_BASE_SECONDS * (2 ** (attempt - 1))


def send_with_retries(
    send: Callable[[], httpx.Response], *, service: str, path: str, log: logging.Logger
) -> httpx.Response:
    """Call ``send`` until it answers with a status that isn't retryable.

    Returns the last response even when it is a failing one, for the caller to
    map. A connection error is retried like a retryable status, and re-raised
    when it happens on the last attempt. Any other exception from ``send``,
    a read or pool timeout included, propagates at once on whichever attempt
    raised it: the request may already have reached the provider, so it is
    never sent twice.
    """
    attempt = 1
    while True:  # every pass either returns, raises, or waits and tries again
        last = attempt == MAX_ATTEMPTS
        try:
            resp = send()
        except CONNECT_ERRORS:
            if last:
                raise
            reason, retry_after = "network error", None
        else:
            if resp.status_code not in RETRYABLE_STATUS or last:
                return resp
            reason, retry_after = str(resp.status_code), resp.headers.get("Retry-After")
        delay = retry_delay(attempt, retry_after)
        log.warning(
            "%s %s (attempt %d/%d) for %s, retrying in %.1fs", service, reason, attempt, MAX_ATTEMPTS, path, delay
        )
        time.sleep(delay)
        attempt += 1
