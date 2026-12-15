#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/29 15:31:52.763003
Revised: 2026/12/15 08:30:57.355144

routers/events.py's GET /events: the auth gate through the test client,
and the stream generator itself driven with asyncio.run() and a fake
request (the sync TestClient can't hold an infinite stream open and issue a
second request without deadlocking). Covers heartbeats, events,
disconnects, the periodic session re-check and the per-account cap.
"""

import asyncio

import pytest
from _events_helpers import InlineLoop
from fastapi import HTTPException

from renar_backend import events


def test_stream_requires_auth(client):
    r = client.get("/events")
    assert r.status_code == 401


def test_stream_rejects_bad_token(client):
    r = client.get("/events", headers={"Authorization": "Bearer not-a-real-token"})
    assert r.status_code == 401


def test_stream_publish_reaches_subscriber_queue(client, alice):
    """Exercises the same subscribe -> publish -> queue path the live SSE
    generator reads from, without needing a second concurrent request on
    the single-threaded TestClient (which would deadlock against the
    still-open stream)."""
    user, _ = alice
    queue = events.subscribe(user["id"], InlineLoop())
    events.publish(user["id"], "settings_changed")
    assert queue.get_nowait() == "settings_changed"


# ---------- gen() body coverage via asyncio.run() ----------
# The gen() closure inside stream() is an async generator that loops
# forever; TestClient can't hold it open and fire concurrent requests
# without deadlocking. Instead we call stream() directly in asyncio.run()
# with a fake request that controls is_disconnected(), exercising every
# branch in gen() without the single-threaded TestClient limitation.


def _make_fake_request(token: str, disconnect_now=lambda: False):
    """Build a minimal fake ASGI request for the stream() handler."""
    call_count = [0]

    class _FakeRequest:
        headers = {"authorization": f"Bearer {token}"}

        async def is_disconnected(self):
            if disconnect_now():
                return True
            call_count[0] += 1
            # Never reports disconnect — caller drives termination via break/aclose()
            return False

    return _FakeRequest()


def test_stream_gen_event_and_heartbeat_paths(client, alice, monkeypatch):
    """
    Covers lines 50-63 + 65:
    - heartbeat path (TimeoutError → yield ": heartbeat")
    - event-yield path (queue item → yield "event: ...")
    - finally cleanup (unsubscribe called via aclose() on break)
    """
    import asyncio

    import renar_backend.routers.events as events_router

    # Shorten heartbeat so the TimeoutError fires in milliseconds
    monkeypatch.setattr(events_router, "_HEARTBEAT_SECONDS", 0.02)

    user, headers = alice
    token = headers["Authorization"].split(" ", 1)[1]
    fake_req = _make_fake_request(token)

    async def run():
        resp = await events_router.stream(fake_req)

        # Schedule an event after one heartbeat has had time to fire
        async def publish_later():
            await asyncio.sleep(0.06)
            events.publish(user["id"], "settings_changed")

        asyncio.create_task(publish_later())

        chunks = []
        async for chunk in resp.body_iterator:
            if isinstance(chunk, bytes):
                chunk = chunk.decode()
            chunks.append(chunk)
            if any("settings_changed" in c for c in chunks):
                break  # aclose() triggers the finally block

        return chunks

    chunks = asyncio.run(run())
    assert any(": heartbeat" in c for c in chunks), f"no heartbeat in {chunks}"
    assert any("settings_changed" in c for c in chunks), f"no event in {chunks}"


def test_stream_gen_disconnect_path(client, alice):
    """
    Covers line 54 (return when is_disconnected() → True on first poll).
    gen() must yield nothing and clean up immediately.
    """
    import asyncio

    import renar_backend.routers.events as events_router

    user, headers = alice
    token = headers["Authorization"].split(" ", 1)[1]
    fake_req = _make_fake_request(token, disconnect_now=lambda: True)

    async def run():
        resp = await events_router.stream(fake_req)
        chunks = []
        async for chunk in resp.body_iterator:
            chunks.append(chunk)
        return chunks

    chunks = asyncio.run(run())
    assert chunks == []


def test_stream_never_read_leaves_no_subscriber(client, alice):
    """A client gone before the first read never starts the body generator.
    The slot is held while the response is pending and released when the
    response ends, so nothing stays registered afterwards."""
    import contextlib

    from starlette.requests import ClientDisconnect

    import renar_backend.routers.events as events_router

    user, headers = alice
    events._subscribers.pop(user["id"], None)
    token = headers["Authorization"].split(" ", 1)[1]

    async def client_gone_before_the_first_read():
        resp = await events_router.stream(_make_fake_request(token))
        assert events.subscriber_count(user["id"]) == 1  # reserved while pending

        async def receive():
            return {"type": "http.disconnect"}

        async def send(message):
            raise OSError("client gone")

        scope = {"type": "http", "asgi": {"spec_version": "2.4"}, "headers": []}
        with contextlib.suppress(ClientDisconnect):
            await resp(scope, receive, send)

    asyncio.run(client_gone_before_the_first_read())
    assert user["id"] not in events._subscribers


def test_the_cap_is_reserved_when_the_response_is_returned(client, alice, monkeypatch):
    """Two streams opened before either body starts: the second is refused,
    so concurrent connects can't all pass a check made later."""
    import renar_backend.routers.events as events_router

    monkeypatch.setattr(events_router, "MAX_STREAMS_PER_USER", 1)
    user, headers = alice
    token = headers["Authorization"].split(" ", 1)[1]

    async def open_two():
        first = await events_router.stream(_make_fake_request(token))
        try:
            with pytest.raises(HTTPException) as refused:
                await events_router.stream(_make_fake_request(token))
            assert refused.value.status_code == 429
        finally:
            for queue in list(events._subscribers.get(user["id"], {})):
                events.unsubscribe(user["id"], queue)
        return first

    asyncio.run(open_two())
    assert events.subscriber_count(user["id"]) == 0


def test_a_stream_ends_once_its_account_is_banned(client, alice, monkeypatch):
    import renar_backend.routers.events as events_router
    from renar_backend.database import SessionLocal
    from renar_backend.models import User

    monkeypatch.setattr(events_router, "_HEARTBEAT_SECONDS", 0.01)
    monkeypatch.setattr(events_router, "_REVALIDATE_SECONDS", 0.0)
    user, headers = alice
    token = headers["Authorization"].split(" ", 1)[1]

    async def run():
        resp = await events_router.stream(_make_fake_request(token))
        chunks = []
        async for chunk in resp.body_iterator:
            chunks.append(chunk)
            with SessionLocal() as db:
                db.get(User, user["id"]).banned = True
                db.commit()
        return chunks

    chunks = asyncio.run(run())
    assert len(chunks) == 1  # one heartbeat while still valid, then the stream ends
    assert events.subscriber_count(user["id"]) == 0


def test_a_stream_busy_with_events_still_ends_once_its_account_is_banned(client, alice, monkeypatch):
    """Regression: the session was re-checked only on a quiet heartbeat, so a stream that
    kept receiving events stayed open after the ban."""
    import renar_backend.routers.events as events_router
    from renar_backend.database import SessionLocal
    from renar_backend.models import User

    monkeypatch.setattr(events_router, "_HEARTBEAT_SECONDS", 5.0)  # no heartbeat in this test
    monkeypatch.setattr(events_router, "_REVALIDATE_SECONDS", 0.0)
    user, headers = alice
    token = headers["Authorization"].split(" ", 1)[1]

    async def run():
        resp = await events_router.stream(_make_fake_request(token))
        events.publish(user["id"], "library_changed")
        chunks = []
        async for chunk in resp.body_iterator:
            chunks.append(chunk)
            with SessionLocal() as db:
                db.get(User, user["id"]).banned = True
                db.commit()
            events.publish(user["id"], "library_changed")  # keeps the stream busy
            if len(chunks) > 3:
                break
        return chunks

    assert asyncio.run(run()) == ["event: library_changed\ndata: {}\n\n"]
    assert events.subscriber_count(user["id"]) == 0


def test_a_valid_stream_keeps_going_after_its_recheck(client, alice, monkeypatch):
    import renar_backend.routers.events as events_router

    monkeypatch.setattr(events_router, "_HEARTBEAT_SECONDS", 0.01)
    monkeypatch.setattr(events_router, "_REVALIDATE_SECONDS", 0.0)
    _, headers = alice
    token = headers["Authorization"].split(" ", 1)[1]

    async def run():
        resp = await events_router.stream(_make_fake_request(token))
        chunks = []
        async for chunk in resp.body_iterator:
            chunks.append(chunk)
            if len(chunks) == 3:
                break
        return chunks

    assert asyncio.run(run()) == [": heartbeat\n\n"] * 3


def test_too_many_open_streams_are_refused(client, alice, monkeypatch):
    import renar_backend.routers.events as events_router

    monkeypatch.setattr(events_router, "MAX_STREAMS_PER_USER", 2)
    user, headers = alice
    queues = [events.subscribe(user["id"], InlineLoop()) for _ in range(2)]
    try:
        assert events.subscriber_count(user["id"]) == 2
        assert client.get("/events", headers=headers).status_code == 429
    finally:
        for queue in queues:
            events.unsubscribe(user["id"], queue)
    assert events.subscriber_count(user["id"]) == 0
