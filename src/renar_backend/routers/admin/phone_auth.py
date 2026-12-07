#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/07 14:30:55.860413
Revised: 2026/12/07 15:39:19.979803

The three JSON routes a paired phone signs in with (pair, challenge, session;
see users/admin_devices.py for the protocol). The Phones page that pairs it is
devices.py.

Each answers one ``401 {"detail": "Refused"}`` whatever was wrong, and each
refusal is an abuse strike, like a failed sign-in.
"""

import logging
from typing import Annotated

from fastapi import APIRouter, Depends, Request
from fastapi.responses import JSONResponse
from pydantic import BaseModel, Field
from sqlalchemy.orm import Session

from ...database import get_db
from ...models import AdminAccount, User
from ...users import admin_devices, admin_session, security
from .login import set_session_cookie, strike

router = APIRouter()
_log = logging.getLogger(__name__)

_REFUSED = {"detail": "Refused"}


def _refused(request: Request, exc: Exception) -> JSONResponse:
    ip = security.client_ip(request)
    _log.warning("phone %s refused ip=%s: %s", request.url.path.rsplit("/", 1)[-1], ip, exc)
    strike(ip)
    return JSONResponse(_REFUSED, status_code=401)


class PairIn(BaseModel):
    code: str = Field(max_length=64)
    name: str = Field(default="", max_length=200)
    public_key: str = Field(max_length=512)  # DER SubjectPublicKeyInfo, base64url


DeviceId = Annotated[int, Field(ge=1, le=2**31 - 1)]  # an INTEGER column


class ChallengeIn(BaseModel):
    device_id: DeviceId


class SessionIn(BaseModel):
    device_id: DeviceId
    challenge: str = Field(max_length=64)
    signature: str = Field(max_length=256)  # ECDSA P-256 SHA-256, DER, base64url


@router.post("/devices/pair", include_in_schema=False)
def phone_pair(request: Request, body: PairIn, db: Session = Depends(get_db)):
    try:
        device = admin_devices.pair(db, body.code, body.name, public_key_b64=body.public_key)
    except admin_devices.DeviceRefused as exc:
        return _refused(request, exc)
    return {"device_id": device.id}


@router.post("/devices/challenge", include_in_schema=False)
def phone_challenge(request: Request, body: ChallengeIn, db: Session = Depends(get_db)):
    try:
        return {"challenge": admin_devices.new_challenge(db, body.device_id)}
    except admin_devices.DeviceRefused as exc:
        return _refused(request, exc)


@router.post("/devices/session", include_in_schema=False)
def phone_session(request: Request, body: SessionIn, db: Session = Depends(get_db)):
    host = request.headers.get("host", "")
    try:
        answer = admin_devices.SignedChallenge(body.device_id, body.challenge, body.signature)
        device = admin_devices.check_signature(db, host, answer)
    except admin_devices.DeviceRefused as exc:
        return _refused(request, exc)
    user, account = db.get(User, device.user_id), db.get(AdminAccount, device.user_id)
    response = JSONResponse({"ok": True})
    kind = admin_session.SessionKind(device_id=device.id)
    set_session_cookie(response, request, admin_session.issue_account_session(account, user, kind))
    return response
