#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/25 10:12:06.645106
Revised: 2026/12/01 10:28:30.133279

Caps the size of every request body. Nothing in front of uvicorn does it
(see docs/design-decisions.md, "No reverse proxy in front of uvicorn"), and
FastAPI reads a whole body, JSON into memory and uploads onto the disk,
before any dependency checks who is sending it.
"""

import logging

from fastapi import HTTPException, status
from starlette.requests import Request
from starlette.responses import JSONResponse
from starlette.types import ASGIApp, Message, Receive, Scope, Send

from . import admin_session
from .auth import user_id_from_token
from .security import is_admin_path

_log = logging.getLogger(__name__)

# The biggest ordinary body is PATCH /auth/profile with two base64 images
# of 8 MB each.
MAX_BODY_BYTES = 20 * 1024 * 1024
# Import archives and APK uploads (200 MB each, checked by their own routes)
# plus multipart overhead, and only from someone signed in.
MAX_UPLOAD_BODY_BYTES = 210 * 1024 * 1024
_TOO_LARGE = "Request body too large"


def _may_upload(request: Request) -> bool:
    authorization = request.headers.get("authorization", "")
    if request.url.path == "/import":
        scheme, _, token = authorization.partition(" ")
        return scheme.lower() == "bearer" and user_id_from_token(token) is not None
    if not is_admin_path(request.url.path):
        return False
    cookie = request.cookies.get(admin_session.COOKIE_NAME)
    # signature only: the route itself checks the session against the database
    return admin_session.api_token_ok(authorization) or admin_session.signed_session(cookie)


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
        limit = MAX_UPLOAD_BODY_BYTES if _may_upload(request) else MAX_BODY_BYTES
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
