#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/29 18:22:03.949779
Revised: 2026/12/01 10:28:40.293435

The failed-load stamp shared by the database-backed caches (site_settings.py,
task_runs.py). A failed load keeps the last value (or the defaults) and is
retried once per FAILURE_TTL, not on every request: a database that is down
costs one attempt a second, not one per request.
"""

FAILURE_TTL = 1.0  # seconds between retries of a failed load


def failed_load_stamp(now: float, ttl: float) -> float:
    """The cache timestamp to store after a failed load, so the cache reads as
    expired FAILURE_TTL seconds from now instead of after its full `ttl`."""
    return now - ttl + FAILURE_TTL
