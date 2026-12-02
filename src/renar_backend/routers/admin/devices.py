#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 08:51:51.456017
Revised: 2026/12/01 10:28:41.275263

Phones: pair a phone with the signed-in admin account, list and remove them,
and the three JSON routes the paired phone uses to sign in (see
users/admin_devices.py for the protocol).

"Pair a phone" asks for a current authenticator code (a phone's own session
can't pair another), then shows a QR code valid for 5 minutes and one use,
holding the panel's address, the pairing code and, when set, the Cloudflare
Access service token of the phone (``CF_ACCESS_PHONE_CLIENT_ID``/``_SECRET``),
which only opens Cloudflare's door: the phone's own key is still needed.

The JSON routes answer one ``401 {"detail": "Refused"}`` whatever was wrong,
and each refusal is an abuse strike, like a failed sign-in.
"""

import html
import json
import logging
from typing import Annotated

import segno
from fastapi import APIRouter, Depends, Form, Request
from fastapi.responses import HTMLResponse, JSONResponse, RedirectResponse
from pydantic import BaseModel, Field
from sqlalchemy.orm import Session

from ...config import settings
from ...database import get_db
from ...models import AdminAccount, User
from ...users import admin_devices, admin_login, admin_session, security
from ...users.auth import require_admin as _require_admin
from ._guard import require_strong
from ._html import _P, _fmt_ts, admin_document
from .login import WRONG_CREDENTIALS, set_session_cookie, strike

router = APIRouter()
_log = logging.getLogger(__name__)

_ICON = "&#x1F4F1;"
_REFUSED = {"detail": "Refused"}
_CSS = """
    .dev-card { max-width: 560px; }
    .dev-card p { color: var(--text-2); font-size: .85rem; line-height: 1.5; margin: 0 0 .7rem; }
    .dev-card form { display: flex; gap: .5rem; align-items: flex-end; flex-wrap: wrap; }
    .dev-card label { display: flex; flex-direction: column; gap: .3rem; font-size: .74rem; color: var(--text-2); }
    .dev-card input { background: var(--bg); border: 1px solid var(--border); color: var(--text);
      border-radius: 8px; padding: .5rem .65rem; font-size: .9rem; font-family: inherit; width: 9rem; }
    .dev-row { display: flex; justify-content: space-between; align-items: center; gap: .8rem;
      padding: .55rem 0; border-bottom: 1px solid var(--border); font-size: .85rem; color: var(--text); }
    .dev-row small { color: var(--text-2); display: block; }
    .dev-btn { background: var(--accent); color: var(--bg); border: none; border-radius: 8px; padding: .55rem .9rem;
      font-size: .85rem; font-weight: 650; cursor: pointer; font-family: inherit; }
    .dev-remove { background: none; border: 1px solid var(--red-line); color: var(--red); border-radius: 8px;
      padding: .35rem .7rem; font-size: .8rem; cursor: pointer; font-family: inherit; }
    .dev-error { background: var(--red-bg); border: 1px solid var(--red-line); color: var(--red);
      border-radius: 8px; padding: .5rem .7rem; font-size: .8rem; margin-bottom: .7rem; }
    .qr { display: inline-block; background: #fff; padding: 10px; border-radius: 8px; line-height: 0; }
"""


def _rows(devices) -> str:
    if not devices:
        return "<p>No phone is paired with your account.</p>"
    return "".join(
        f"""<div class="dev-row"><div>{html.escape(d.name)}
          <small>paired {_fmt_ts(d.created_at)} &middot; last used {_fmt_ts(d.last_used_at)}</small></div>
          <form method="post" action="{_P}/devices/{d.id}/remove"><button class="dev-remove">Remove</button></form>
        </div>"""
        for d in devices
    )


def _devices_page(db: Session, admin: admin_session.AdminUser, *, error: str | None = None) -> str:
    devices = admin_devices.devices_of(db, admin.user_id)
    error_html = f'<div class="dev-error" role="alert">{html.escape(error)}</div>' if error else ""
    full = len(devices) >= admin_devices.MAX_DEVICES
    pair = (
        f"<p>You have {admin_devices.MAX_DEVICES} phones, the most one account can pair. Remove one first.</p>"
        if full
        else f"""<p>To pair a phone, type a code from your authenticator, then scan the QR code with the
          renar admin app within 5 minutes.</p>
          <form method="post" action="{_P}/devices/pair-code">
            <label>Authenticator code
              <input name="code" autocomplete="one-time-code" inputmode="numeric" pattern="[0-9 ]{{6,7}}"
                     maxlength="7" required>
            </label>
            <button class="dev-btn" type="submit">Pair a phone</button>
          </form>"""
    )
    body = f"""<section class="card dev-card">{error_html}{_rows(devices)}</section>
      <section class="card dev-card" style="margin-top:1rem">{pair}</section>"""
    return admin_document("Phones", _ICON, body, _CSS)


def qr_payload(request: Request, code: str) -> dict:
    """What the QR code holds for the phone."""
    payload = {"v": 1, "server": f"{request.url.scheme}://{request.headers.get('host', '')}{_P}", "code": code}
    if settings.cf_access_phone_client_id:
        payload["cf_client_id"] = settings.cf_access_phone_client_id
        payload["cf_client_secret"] = settings.cf_access_phone_client_secret
    return payload


@router.get("/devices", response_class=HTMLResponse, include_in_schema=False)
def devices_page(request: Request, _: str = Depends(_require_admin), db: Session = Depends(get_db)):
    return HTMLResponse(_devices_page(db, request.state.admin))


@router.post("/devices/pair-code", response_class=HTMLResponse, include_in_schema=False)
def pair_code(
    request: Request,
    code: str = Form(""),
    _: str = Depends(_require_admin),
    __: None = Depends(require_strong),
    db: Session = Depends(get_db),
):
    admin = request.state.admin
    if not admin_login.use_authenticator_code(db, db.get(AdminAccount, admin.user_id), code):
        strike(security.client_ip(request))
        return HTMLResponse(_devices_page(db, admin, error=WRONG_CREDENTIALS), status_code=401)
    pairing = admin_devices.new_pairing_code(admin.user_id)
    qr = segno.make(json.dumps(qr_payload(request, pairing))).svg_inline(scale=4, dark="#000", light="#fff")
    body = f"""<section class="card dev-card"><p>Scan this with the renar admin app within 5 minutes.
      It works once.</p><div class="qr">{qr}</div>
      <p style="margin-top:.8rem"><a href="{_P}/devices">Done</a></p></section>"""
    return HTMLResponse(admin_document("Pair a phone", _ICON, body, _CSS), headers={"Cache-Control": "no-store"})


@router.post("/devices/{device_id}/remove", include_in_schema=False)
def remove_device(device_id: int, request: Request, _: str = Depends(_require_admin), db: Session = Depends(get_db)):
    admin = request.state.admin
    if admin_devices.remove(db, admin.user_id, device_id):
        db.commit()
        _log.warning("admin %s removed phone id=%s", admin.username, device_id)
    return RedirectResponse(f"{_P}/devices", status_code=303)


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
        device = admin_devices.pair(db, body.code, body.name, body.public_key)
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
        device = admin_devices.check_signature(db, host, body.device_id, body.challenge, body.signature)
    except admin_devices.DeviceRefused as exc:
        return _refused(request, exc)
    user, account = db.get(User, device.user_id), db.get(AdminAccount, device.user_id)
    response = JSONResponse({"ok": True})
    kind = admin_session.SessionKind(device_id=device.id)
    set_session_cookie(response, request, admin_session.issue_account_session(account, user, kind))
    return response
