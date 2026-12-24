#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/07/28 21:20:00.000000
Revised: 2026/12/24 20:21:41.663571

Covers events.py's in-process pub/sub directly: subscribe, publish from
any thread, full queues and closed loops. The GET /events stream that reads
from it is in test_events_stream.py.
"""

import asyncio
import logging
import threading

from _events_helpers import InlineLoop
from _waits import PATIENCE_S

from renar_backend import events


def test_subscribe_unsubscribe_registers_and_cleans_up():
    queue = events.subscribe(1, InlineLoop())
    assert 1 in events._subscribers
    assert queue in events._subscribers[1]
    events.unsubscribe(1, queue)
    assert 1 not in events._subscribers


def test_unsubscribe_unknown_user_is_a_noop():
    events.unsubscribe(999, asyncio.Queue())


def test_publish_delivers_to_subscribed_queue():
    queue = events.subscribe(1, InlineLoop())
    events.publish(1, "settings_changed")
    assert queue.get_nowait() == "settings_changed"


def test_publish_noop_for_user_with_no_subscribers():
    events.publish(42, "settings_changed")  # must not raise


def test_publish_drops_when_queue_full():
    queue = events.subscribe(1, InlineLoop())
    for _ in range(queue.maxsize):
        queue.put_nowait("settings_changed")
    events.publish(1, "settings_changed")  # must not raise despite QueueFull
    assert queue.qsize() == queue.maxsize


def test_publish_only_reaches_subscribers_of_that_user():
    queue_a = events.subscribe(1, InlineLoop())
    queue_b = events.subscribe(2, InlineLoop())
    events.publish(1, "settings_changed")
    assert queue_a.get_nowait() == "settings_changed"
    assert queue_b.qsize() == 0


def test_publish_from_a_worker_thread_runs_on_the_readers_loop(monkeypatch):
    """An asyncio.Queue may only be touched from its own loop; publish() is
    called from worker threads, where a bare put_nowait also left a sleeping
    loop asleep."""
    ran_in = []
    real_offer = events._offer
    monkeypatch.setattr(events, "_offer", lambda *args: (ran_in.append(threading.get_ident()), real_offer(*args)))

    async def run() -> str:
        queue = events.subscribe(7, asyncio.get_running_loop())
        try:
            await asyncio.to_thread(events.publish, 7, "library_changed")
            return await asyncio.wait_for(queue.get(), timeout=PATIENCE_S)
        finally:
            events.unsubscribe(7, queue)

    assert asyncio.run(run()) == "library_changed"
    assert ran_in == [threading.get_ident()]


def test_publish_to_a_closed_loop_is_dropped_and_logged(caplog):
    loop = asyncio.new_event_loop()
    loop.close()
    queue = events.subscribe(8, loop)
    try:
        with caplog.at_level(logging.INFO, logger=events.__name__):
            events.publish(8, "library_changed")
    finally:
        events.unsubscribe(8, queue)
    assert queue.empty()
    assert "event loop has closed" in caplog.text


def test_try_subscribe_refuses_at_the_limit_and_registers_nothing_when_refused():
    user_id = 4242
    held = [events.try_subscribe(user_id, InlineLoop(), limit=2) for _ in range(2)]
    try:
        assert all(queue is not None for queue in held)
        assert events.try_subscribe(user_id, InlineLoop(), limit=2) is None
        assert events.subscriber_count(user_id) == 2
    finally:
        for queue in held:
            events.unsubscribe(user_id, queue)
    assert user_id not in events._subscribers  # the refusal left no empty entry behind


def test_try_subscribe_refuses_outright_at_a_zero_limit():
    assert events.try_subscribe(4243, InlineLoop(), limit=0) is None
    assert 4243 not in events._subscribers
