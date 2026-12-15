#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 03:01:11.118981
Revised: 2026/12/14 03:43:42.467396

A value an operator must see once, handed from one request to the next: the
redirect after a POST carries only a random token, and the value waits here
under it. Taking it spends it, so it is shown once and then gone; an unspent
one expires after ``lifetime_seconds``, and at most ``max_items`` wait at once
(the oldest is dropped first). Process-local like the other in-memory stores
(one uvicorn worker); a restart only means the operator creates it again.

Nothing here is written to a URL, a log or the database, which is why the
invite code made in the admin panel travels this way: a URL is kept by access
logs, browser history and Referer headers.
"""

import logging
import secrets
import threading
import time
from collections import OrderedDict

_log = logging.getLogger(__name__)


class ShownOnce:
    """Random tokens mapped to values, each taken at most once, in bounded time and number."""

    def __init__(self, lifetime_seconds: float, max_items: int):
        self._lifetime = lifetime_seconds
        self._max_items = max_items
        # token -> (when it expires, the value); insertion order is expiry order
        self._items: OrderedDict[str, tuple[float, str]] = OrderedDict()
        self._lock = threading.Lock()

    def put(self, value: str) -> str:
        """Hold ``value`` and return the token that takes it back."""
        token = secrets.token_urlsafe(24)
        now = time.monotonic()
        with self._lock:
            self._drop_expired(now)
            while len(self._items) >= self._max_items:
                self._items.popitem(last=False)
                _log.warning("a shown-once value was dropped unseen: the store is full")
            self._items[token] = (now + self._lifetime, value)
        return token

    def take(self, token: str | None) -> str | None:
        """The value held under ``token``, which is then gone; None when there is none or it expired."""
        if not token:
            return None
        with self._lock:
            self._drop_expired(time.monotonic())
            entry = self._items.pop(token, None)
        return None if entry is None else entry[1]

    def _drop_expired(self, now: float) -> None:
        while self._items and next(iter(self._items.values()))[0] <= now:
            self._items.popitem(last=False)
