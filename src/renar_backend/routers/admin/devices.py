#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 08:51:51.456017
Revised: 2026/12/26 00:42:09.196224

Phones: pair a phone with the signed-in admin account, list and remove them.
The JSON routes the paired phone signs in with are in phone_auth.py.

"Pair a phone" asks for a current authenticator code, also from a paired
phone's own session, then shows a QR code valid for 5 minutes and one use,
holding the panel's address, the pairing code and, when set, the Cloudflare
Access service token of the phone (``CF_ACCESS_PHONE_CLIENT_ID``/``_SECRET``),
which only opens Cloudflare's door: the phone's own key is still needed.
"""

import html
import json
import logging

import segno
from fastapi import APIRouter, Depends, Form, Request
from fastapi.responses import HTMLResponse, RedirectResponse
from sqlalchemy.orm import Session

from ...config import settings
from ...database import get_db
from ...users import admin_devices, admin_session, security
from ...users.auth import require_admin as _require_admin
from ._html import _P, _fmt_ts, admin_document
from ._panel_ui import PANEL_UI_CSS, card, code_field
from ._panel_ui import error as error_html
from ._reauth import confirm_with_code

router = APIRouter()
_log = logging.getLogger(__name__)

_ICON = "&#x1F4F1;"
_CSS = (
    PANEL_UI_CSS
    + """
    .pair-countdown { color: var(--text-3); font-size: .8rem; text-align: center; font-variant-numeric: tabular-nums; }
"""
)


def _rows(devices) -> str:
    if not devices:
        return """<div class="pu-empty"><div class="pu-empty-icon" aria-hidden="true">&#x1F4F1;</div>
          <p class="pu-lead">No phone is paired with your account.</p>
          <p>A paired phone opens this panel in the renar admin app without your password.</p></div>"""
    items = "".join(
        f"""<div class="pu-item"><div><div class="pu-item-name">{html.escape(d.name)}</div>
          <div class="pu-item-meta">paired {_fmt_ts(d.created_at)} &middot; last used {_fmt_ts(d.last_used_at)}</div>
          </div><form method="post" action="{_P}/devices/{d.id}/remove">
          <button class="pu-btn-danger" type="submit">Remove</button></form></div>"""
        for d in devices
    )
    return f'<div class="pu-list">{items}</div>'


def _pair_card(full: bool) -> str:
    if full:
        body = f"<p>You have {admin_devices.MAX_DEVICES} phones, the most one account can pair. Remove one first.</p>"
    else:
        body = f"""<ol class="pu-steps">
          <li>Install the renar admin app on the phone.</li>
          <li>Type a code from your authenticator here.</li>
          <li>Scan the QR code this shows with the app within 5 minutes.</li>
        </ol>
        <form class="pu-row" method="post" action="{_P}/devices/pair-code">
          {code_field()}
          <button class="pu-btn" type="submit">Pair a phone</button>
        </form>"""
    return card("Pair a phone", body)


def _devices_page(db: Session, admin: admin_session.AdminUser, *, error: str | None = None) -> str:
    devices = admin_devices.devices_of(db, admin.user_id)
    full = len(devices) >= admin_devices.MAX_DEVICES
    count = f"{len(devices)} of {admin_devices.MAX_DEVICES}"
    paired = card("Paired phones", error_html(error) + _rows(devices), aside=count)
    return admin_document("Phones", _ICON, f'<div class="pu-stack">{paired}{_pair_card(full)}</div>', extra_css=_CSS)


_COUNTDOWN_SCRIPT = """<script>
(() => {
  const out = document.querySelector('.pair-countdown');
  const end = Date.now() + 5 * 60 * 1000;
  const tick = () => {
    const left = Math.max(0, Math.round((end - Date.now()) / 1000));
    out.textContent = left ? 'Expires in ' + Math.floor(left / 60) + ':' + String(left % 60).padStart(2, '0')
      : 'Expired: go back and pair again.';
    if (left) setTimeout(tick, 1000);
  };
  tick();
})();
</script>"""


def qr_payload(request: Request, code: str) -> dict:
    """What the QR code holds for the phone."""
    scheme = security.request_scheme(request)
    payload = {"v": 1, "server": f"{scheme}://{request.headers.get('host', '')}{_P}", "code": code}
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
    db: Session = Depends(get_db),
):
    admin = request.state.admin
    refusal = confirm_with_code(request, db, admin, code=code)
    if refusal is not None:
        return HTMLResponse(_devices_page(db, admin, error=refusal.message), status_code=refusal.status_code)
    try:
        pairing = admin_devices.new_pairing_code(db, admin.user_id)
    except admin_devices.DeviceRefused as exc:  # every pending slot is taken (a flood of pairings)
        _log.warning("admin %s could not get a pairing code: %s", admin.username, exc)
        busy = "Too many pairings are waiting; try again in 5 minutes."
        return HTMLResponse(_devices_page(db, admin, error=busy), status_code=503)
    qr = segno.make(json.dumps(qr_payload(request, pairing))).svg_inline(scale=4, dark="#000", light="#fff")
    body = f"""<p class="pu-lead">Scan this with the renar admin app</p>
      <p>It works once, within 5 minutes.</p>
      <div class="pu-qr">{qr}</div>
      <div class="pair-countdown" aria-live="polite">Expires in 5:00</div>
      <div class="pu-actions"><a class="pu-btn-ghost" href="{_P}/devices">Done</a></div>"""
    page = admin_document(
        "Pair a phone", _ICON, f'<div class="pu-stack">{card("Pair a phone", body)}</div>', extra_css=_CSS
    )
    page = page.replace("</body>", f"{_COUNTDOWN_SCRIPT}\n</body>", 1)
    return HTMLResponse(page, headers={"Cache-Control": "no-store"})


@router.post("/devices/{device_id}/acknowledge", include_in_schema=False)
def acknowledge_device(
    device_id: int,
    request: Request,
    code: str = Form(""),
    _: str = Depends(_require_admin),
    db: Session = Depends(get_db),
):
    """ "It was me" on the dashboard's new-phone notice. A phone's own session
    also types an authenticator code: a phone paired by someone else must not
    hide its own notice."""
    admin = request.state.admin
    refusal = None if admin.strong else confirm_with_code(request, db, admin, code=code)
    if refusal is not None:
        return HTMLResponse(_devices_page(db, admin, error=refusal.message), status_code=refusal.status_code)
    if admin_devices.acknowledge(db, admin.user_id, device_id):
        db.commit()
        _log.info("admin %s confirmed pairing phone id=%s", admin.username, device_id)
    return RedirectResponse(f"{_P}/", status_code=303)


@router.post("/devices/{device_id}/remove", include_in_schema=False)
def remove_device(device_id: int, request: Request, _: str = Depends(_require_admin), db: Session = Depends(get_db)):
    admin = request.state.admin
    if admin_devices.remove(db, admin.user_id, device_id):
        db.commit()
        _log.warning("admin %s removed phone id=%s", admin.username, device_id)
    return RedirectResponse(f"{_P}/devices", status_code=303)
