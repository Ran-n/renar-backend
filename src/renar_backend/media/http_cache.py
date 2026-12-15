#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/07/13 09:45:00.000000
Revised: 2026/12/10 05:42:09.332296

Small in-memory TTL cache for read-only external API responses (TMDB, Open Library).
Per-process, not persisted — tmdb_store.py is the place for anything that
needs to survive a restart.
"""

import threading
import time
from collections import OrderedDict


class TTLCache:
    """Least recently used first: a hit or a write moves its key to the back.
    When a write overflows the cache, expired entries go first (one scan, paid
    only when full), then the front (the entry used longest ago) while it is
    still over. A live entry is never evicted while an expired one remains.
    An expired entry is also dropped when it is next asked for."""

    def __init__(self, ttl_seconds: float, max_entries: int):
        self.ttl_seconds = ttl_seconds
        self.max_entries = max_entries
        self._data: OrderedDict[tuple, tuple[float, object]] = OrderedDict()
        # every request thread shares one cache, and an LRU move mutates it on every hit
        self._lock = threading.Lock()

    def get(self, key: tuple):
        with self._lock:
            hit = self._data.get(key)
            if hit is None:
                return None
            expires, value = hit
            if expires <= time.time():
                del self._data[key]
                return None
            self._data.move_to_end(key)
            return value

    def put(self, key: tuple, value: object) -> None:
        """Insert or refresh `key`, evicting entries so the cache can't grow
        without bound (see the class docstring for which ones go first)."""
        with self._lock:
            self._data[key] = (time.time() + self.ttl_seconds, value)
            self._data.move_to_end(key)
            if len(self._data) > self.max_entries:
                self._evict_when_full()

    def clear(self) -> None:
        """Forget every entry (the test suite's reset between tests)."""
        with self._lock:
            self._data.clear()

    def _evict_when_full(self) -> None:
        """Caller holds the lock. Sweep the expired entries, then pop the least
        recently used while the cache is still over its limit."""
        now = time.time()
        for key in [key for key, (expires, _) in self._data.items() if expires <= now]:
            del self._data[key]
        while len(self._data) > self.max_entries:
            self._data.popitem(last=False)
