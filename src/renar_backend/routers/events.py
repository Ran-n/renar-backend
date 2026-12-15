#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/07/28 15:40:00.000000
Revised: 2026/12/15 08:30:40.351433

Server-Sent Events stream: pushes account-level events (`settings_changed`,
`library_changed`, `comment_changed` and `notification_changed`) to every
open session of the caller's account, so a change on one device (a
language or theme, a watch, a comment) is picked up by others without
waiting on their next navigation or app-resume. See events.py for the
in-process pub/sub this reads from, and docs/design-decisions.md for why
SSE over plain httpx rather than a WebSocket (the `websockets` package has
no prebuilt wheels for the frontend's Android/iOS build targets).
"""

import asyncio
import logging
from collections.abc import AsyncIterator, Callable

import anyio
from fastapi import APIRouter, HTTPException, Request, status
from starlette.responses import StreamingResponse
from starlette.types import Receive, Scope, Send

from ..database import RequestSessionLocal
from ..events import try_subscribe, unsubscribe
from ..users.auth import get_current_user

router = APIRouter(prefix="/events", tags=["events"])
_log = logging.getLogger(__name__)

_HEARTBEAT_SECONDS = 25.0
# A stream can stay open for hours: its token is checked again this often,
# so a ban, a password change or a deleted account ends it.
_REVALIDATE_SECONDS = 300.0
# Open streams per account: one per signed-in device is the normal case.
MAX_STREAMS_PER_USER = 10


def _bearer_token(request: Request) -> str:
    auth = request.headers.get("authorization", "")
    scheme, _, token = auth.partition(" ")
    if scheme.lower() != "bearer" or not token:
        raise HTTPException(status_code=status.HTTP_401_UNAUTHORIZED, detail="Not authenticated")
    return token


def _user_id(token: str) -> int:
    # Resolve identity with a short-lived DB session rather than the usual
    # Depends(get_current_user) — that would hold a pooled connection open
    # for as long as this SSE connection stays open (could be hours), and
    # this stream doesn't otherwise touch the database.
    with RequestSessionLocal() as db:
        return get_current_user(token=token, db=db).id


async def _still_signed_in(token: str) -> bool:
    try:
        await anyio.to_thread.run_sync(_user_id, token)
    except HTTPException as exc:
        _log.info("event stream ended: its session is no longer valid (%s)", exc.status_code)
        return False
    return True


class _ReservedStream(StreamingResponse):
    """An event stream that holds its subscriber slot from the moment the
    response is returned until the response ends. The body generator may never
    start (a client gone before its first read), so the release can't rely on
    the generator's own finally: it runs here, whatever happened to the body."""

    def __init__(self, body: AsyncIterator[str], release: Callable[[], None]):
        super().__init__(body, media_type="text/event-stream")
        self._release = release

    async def __call__(self, scope: Scope, receive: Receive, send: Send) -> None:
        try:
            await super().__call__(scope, receive, send)
        finally:
            self._release()


async def _next_event(queue: asyncio.Queue) -> str | None:
    """The next queued event type, or None when none came within the heartbeat interval."""
    try:
        return await asyncio.wait_for(queue.get(), timeout=_HEARTBEAT_SECONDS)
    except TimeoutError:
        return None


async def _recheck_if_due(token: str, loop: asyncio.AbstractEventLoop, recheck_at: float) -> float | None:
    """The next time to re-check the session, or None when it has ended and
    the stream must close."""
    if loop.time() < recheck_at:
        return recheck_at
    if not await _still_signed_in(token):
        return None
    return loop.time() + _REVALIDATE_SECONDS


async def _events(request: Request, queue: asyncio.Queue, token: str, *, release: Callable[[], None]):
    loop = asyncio.get_running_loop()
    recheck_at = loop.time() + _REVALIDATE_SECONDS
    try:
        while not await request.is_disconnected():
            # Checked every turn, not only on a quiet heartbeat: a stream busy with events
            # must still close within _REVALIDATE_SECONDS of its session ending.
            recheck_at = await _recheck_if_due(token, loop, recheck_at)
            if recheck_at is None:
                return
            event_type = await _next_event(queue)
            if event_type is not None:
                yield f"event: {event_type}\ndata: {{}}\n\n"
                continue
            # SSE comment line — keeps proxies/idle timeouts from closing the connection
            yield ": heartbeat\n\n"
    finally:
        release()


@router.get("")
async def stream(request: Request):
    token = _bearer_token(request)
    # In a worker thread: waiting for a pooled connection here would stop
    # every other request with it.
    user_id = await anyio.to_thread.run_sync(_user_id, token)
    # Reserved now, before the response goes out: a check made when the body
    # starts would let concurrent connects all pass it and exceed the cap.
    queue = try_subscribe(user_id, asyncio.get_running_loop(), MAX_STREAMS_PER_USER)
    if queue is None:
        raise HTTPException(status_code=status.HTTP_429_TOO_MANY_REQUESTS, detail="Too many open event streams")

    def release() -> None:
        unsubscribe(user_id, queue)  # idempotent: the body's finally and the response's may both call it

    return _ReservedStream(_events(request, queue, token, release=release), release)
