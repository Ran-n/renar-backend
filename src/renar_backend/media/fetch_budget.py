#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/29 15:41:52.540733
Revised: 2026/12/25 19:50:20.385916

What anonymous callers may make this server fetch and keep: the public TMDB
image proxy stores every image it fetches forever, so a crawler walking
TMDB's image names would grow the store and our TMDB traffic without bound.
Each IP gets a budget of upstream fetches per window (cached images are
free), and a name TMDB answered 404 for is remembered for a while instead
of being asked again. The same budget counts bytes when each ``take`` says
what it costs.

In-process, like the rest of the anti-abuse state (single worker).
"""

import threading
import time
from collections import OrderedDict, deque


class FetchBudget:
    """At most ``limit`` upstream fetches (or bytes, see ``cost``) per IP in any ``window`` seconds."""

    def __init__(self, limit: int, window: float, max_tracked: int = 10_000):
        self.limit, self.window, self.max_tracked = limit, window, max_tracked
        self._spent: OrderedDict[str, deque[tuple[float, int]]] = OrderedDict()
        self._lock = threading.Lock()

    def clear(self) -> None:
        with self._lock:
            self._spent.clear()

    def take(self, ip: str, now: float | None = None, *, cost: int = 1) -> bool:
        """Spend ``cost`` (one fetch) for ``ip``; False, spending nothing, when its budget has no room for it."""
        now = time.monotonic() if now is None else now
        with self._lock:
            spent = self._spent.setdefault(ip, deque())
            self._spent.move_to_end(ip)
            while spent and spent[0][0] <= now - self.window:
                spent.popleft()
            if sum(paid for _, paid in spent) + cost > self.limit:
                return False
            spent.append((now, cost))
            while len(self._spent) > self.max_tracked:  # rotating addresses can't grow it forever
                self._spent.popitem(last=False)
            return True


class MissCache:
    """Keys an upstream answered "not found" for, kept ``ttl`` seconds, the
    oldest dropped first past ``size``."""

    def __init__(self, ttl: float, size: int):
        self.ttl, self.size = ttl, size
        self._until: OrderedDict[str, float] = OrderedDict()
        self._lock = threading.Lock()

    def clear(self) -> None:
        with self._lock:
            self._until.clear()

    def add(self, key: str, now: float | None = None) -> None:
        now = time.monotonic() if now is None else now
        with self._lock:
            self._until[key] = now + self.ttl
            self._until.move_to_end(key)
            while len(self._until) > self.size:
                self._until.popitem(last=False)

    def __contains__(self, key: str) -> bool:
        now = time.monotonic()
        with self._lock:
            until = self._until.get(key)
            if until is None:
                return False
            if until <= now:
                del self._until[key]
                return False
            return True
