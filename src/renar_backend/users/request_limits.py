#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/25 10:12:06.645106
Revised: 2026/12/25 19:50:20.839070

Caps the size of every request body. Nothing in front of uvicorn does it
(see docs/design-decisions.md, "No reverse proxy in front of uvicorn"), and
FastAPI reads a whole body, JSON into memory and uploads onto the disk,
before any dependency checks who is sending it.
"""

import logging
import re

from fastapi import HTTPException, status
from starlette.requests import Request
from starlette.responses import JSONResponse
from starlette.types import ASGIApp, Message, Receive, Scope, Send

from . import admin_session
from .auth import user_id_from_token
from .security import is_admin_path

_log = logging.getLogger(__name__)

# The biggest ordinary body is a library entry with its 10,000 characters of
# notes, or a list of 2,000 items put in another order: well under 100 KB.
MAX_BODY_BYTES = 1024 * 1024
# PATCH /auth/profile carries two base64 images of 8 MB each, a custom poster,
# backdrop or still one; only from someone signed in.
MAX_PICTURE_BODY_BYTES = 20 * 1024 * 1024
# Import archives and APK uploads (200 MB each, checked by their own routes)
# plus multipart overhead, and only from someone signed in.
MAX_UPLOAD_BODY_BYTES = 210 * 1024 * 1024
_TOO_LARGE = "Request body too large"
_PICTURE_ROUTES = re.compile(
    r"PATCH /auth/profile|PUT /media/[^/]+/(?:poster|backdrop)|PUT /media/[^/]+/episodes/[^/]+/[^/]+/still"
)


def _signed_in(authorization: str) -> bool:
    # signature only, as for the admin session below: the route itself checks the account
    scheme, _, token = authorization.partition(" ")
    return scheme.lower() == "bearer" and user_id_from_token(token) is not None


def _limit(request: Request) -> int:
    """The most bytes this request's body may have."""
    path = request.url.path
    authorization = request.headers.get("authorization", "")
    if is_admin_path(path):
        cookie = request.cookies.get(admin_session.COOKIE_NAME)
        trusted = admin_session.api_token_ok(authorization) or admin_session.signed_session(cookie)
        return MAX_UPLOAD_BODY_BYTES if trusted else MAX_BODY_BYTES
    if path == "/import":
        larger = MAX_UPLOAD_BODY_BYTES
    elif _PICTURE_ROUTES.fullmatch(f"{request.method} {path}"):
        larger = MAX_PICTURE_BODY_BYTES
    else:
        return MAX_BODY_BYTES
    return larger if _signed_in(authorization) else MAX_BODY_BYTES


def _declared_length(request: Request) -> int:
    """0 when absent (a chunked body is counted as it arrives) or malformed."""
    length = request.headers.get("content-length", "")
    return int(length) if length.isascii() and length.isdigit() else 0


class BodyLimitMiddleware:
    def __init__(self, app: ASGIApp):
        self.app = app

    async def __call__(self, scope: Scope, receive: Receive, send: Send) -> None:
        if scope["type"] != "http":
            await self.app(scope, receive, send)
            return
        request = Request(scope)
        limit = _limit(request)
        if _declared_length(request) > limit:
            _log.warning("%s %s refused: body over %d bytes", request.method, request.url.path, limit)
            response = JSONResponse({"detail": _TOO_LARGE}, status_code=status.HTTP_413_CONTENT_TOO_LARGE)
            await response(scope, receive, send)
            return
        await self.app(scope, _counted(receive, limit), send)


def _counted(receive: Receive, limit: int) -> Receive:
    """`receive`, refusing a body that turns out longer than `limit`. The
    HTTPException surfaces where the body is read, which FastAPI answers."""
    received = 0

    async def counting_receive() -> Message:
        nonlocal received
        message = await receive()
        received += len(message.get("body", b""))
        if received > limit:
            raise HTTPException(status_code=status.HTTP_413_CONTENT_TOO_LARGE, detail=_TOO_LARGE)
        return message

    return counting_receive
