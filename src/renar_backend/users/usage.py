#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/07/09 09:30:00.000000
Revised: 2026/12/10 00:20:03.671307

Per-endpoint usage tracking.

UsageTrackingMiddleware counts one aggregated counter per (HTTP method, route
template, user) for the endpoint_stats table, in memory; usage_counts.py writes
the counters in batches every few seconds. It keys on the route *template*
(`/media/{item_id}`, never `/media/42`), so the table is bounded by the number
of endpoints rather than by traffic — an upserted counter, never one row per
request (mirroring how the abuse guard persists strikes).

Only requests the router actually dispatched are counted: `scope["route"]` is
set by Starlette during routing, so anything short-circuited earlier by the
abuse guard (bans, rate-limit 429s) never reaches this and isn't counted. The
admin panel's own pages are excluded so watching the dashboard doesn't inflate
the numbers it shows.
"""

import logging

from starlette.datastructures import Headers
from starlette.requests import Request
from starlette.types import ASGIApp, Message, Receive, Scope, Send

from . import usage_counts
from .auth import user_id_from_token
from .security import is_admin_path

_log = logging.getLogger(__name__)

# Infrastructure / self-referential paths that aren't real product usage.
_UNTRACKED_PATHS = frozenset({"/", "/health", "/robots.txt", "/openapi.json", "/docs", "/redoc", "/favicon.ico"})


def _bearer_user_id(request: Request) -> int | None:
    header = request.headers.get("authorization", "")
    if header.lower().startswith("bearer "):
        return user_id_from_token(header[7:])
    return None


def _tracked_template(request: Request) -> str | None:
    template = getattr(request.scope.get("route"), "path", None)
    if not template or template in _UNTRACKED_PATHS or is_admin_path(template):
        return None
    return template


def _is_event_stream(start: Message) -> bool:
    return Headers(raw=start["headers"]).get("content-type", "").startswith("text/event-stream")


def _record_request(request: Request) -> None:
    template = _tracked_template(request)
    if template is not None:
        usage_counts.count(request.method, template, _bearer_user_id(request))


class UsageTrackingMiddleware:
    """Counts the request once it is over, in memory (usage_counts.py writes
    the counters in batches), so a request never waits on the database for
    it. Plain ASGI: a BaseHTTPMiddleware background task would still run
    inside the request."""

    def __init__(self, app: ASGIApp):
        self.app = app

    async def __call__(self, scope: Scope, receive: Receive, send: Send) -> None:
        if scope["type"] != "http":
            await self.app(scope, receive, send)
            return
        streamed = False

        async def send_noting_streams(message: Message) -> None:
            # An event stream ends with the client hanging up or the server
            # stopping; it holds no connection, so it is recorded as it opens.
            nonlocal streamed
            if message["type"] == "http.response.start" and _is_event_stream(message):
                streamed = True
                _record_request(Request(scope))
            await send(message)

        await self.app(scope, receive, send_noting_streams)
        if not streamed:
            _record_request(Request(scope))
