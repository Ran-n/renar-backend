#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/07/28 15:40:00.000000
Revised: 2026/12/02 18:54:53.656867

In-process pub/sub for pushing account-level events (e.g. a settings change)
to every open session of a user, over the `/events` SSE stream in
routers/events.py.

Single-worker only, like the anti-abuse rate-limit state (see
docs/design-decisions.md) — a registry keyed by user_id living in this
process's memory doesn't see connections held by other workers. Move to
Redis pub/sub if the backend ever runs with more than one.
"""

import asyncio
import logging
import threading

_log = logging.getLogger(__name__)

_lock = threading.Lock()
# Each queue with the event loop that reads it: an asyncio.Queue may only be
# touched from its own loop, and publish() runs in worker threads.
_subscribers: dict[int, dict[asyncio.Queue, asyncio.AbstractEventLoop]] = {}


def subscribe(user_id: int, loop: asyncio.AbstractEventLoop) -> asyncio.Queue:
    """Register a session whose reader runs on `loop`; pair with unsubscribe()."""
    queue: asyncio.Queue = asyncio.Queue(maxsize=8)
    with _lock:
        _subscribers.setdefault(user_id, {})[queue] = loop
    return queue


def try_subscribe(user_id: int, loop: asyncio.AbstractEventLoop, limit: int) -> asyncio.Queue | None:
    """subscribe(), refused with None when the user already has `limit`
    sessions open. The count and the registration happen under one lock, so
    concurrent connects can't all pass the check and exceed the limit."""
    queue: asyncio.Queue = asyncio.Queue(maxsize=8)
    with _lock:
        if len(_subscribers.get(user_id, {})) >= limit:
            return None
        _subscribers.setdefault(user_id, {})[queue] = loop
    return queue


def subscriber_count(user_id: int) -> int:
    """How many sessions of this user are listening right now."""
    with _lock:
        return len(_subscribers.get(user_id, {}))


def unsubscribe(user_id: int, queue: asyncio.Queue) -> None:
    with _lock:
        queues = _subscribers.get(user_id)
        if queues is not None:
            queues.pop(queue, None)
            if not queues:
                del _subscribers[user_id]


def publish(user_id: int, event_type: str) -> None:
    """Fire-and-forget, from any thread: drop the event for any session whose
    queue is full rather than block the caller (a profile PATCH request) on a
    slow reader."""
    with _lock:
        targets = list(_subscribers.get(user_id, {}).items())
    for queue, loop in targets:
        try:
            loop.call_soon_threadsafe(_offer, queue, event_type)
        except RuntimeError:
            _log.info("%s event for user %s dropped: its session's event loop has closed", event_type, user_id)


def _offer(queue: asyncio.Queue, event_type: str) -> None:
    try:
        queue.put_nowait(event_type)
    except asyncio.QueueFull:
        _log.info("%s event dropped: the session's queue is full", event_type)
