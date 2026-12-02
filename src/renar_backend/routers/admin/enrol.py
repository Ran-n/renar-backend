#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/30 22:12:15.871562
Revised: 2026/12/01 10:28:41.382109

"Set up your authenticator": the one page an admin account without an
authenticator can open after signing in with username and password.

It shows a new secret as a QR code and as text, carried in the enrol
session sealed for the account (users/admin_enrol.py), and asks for one code
from it. A correct code stores the secret, turns the session into a full one
and shows the account's ten recovery codes once (security.py); a wrong one is
an abuse strike, like a failed sign-in.
"""

import html
import logging

import pyotp
import segno
from fastapi import APIRouter, Depends, Form, Request
from fastapi.responses import HTMLResponse, RedirectResponse
from sqlalchemy.orm import Session

from ...database import get_db
from ...models import AdminAccount, User
from ...users import admin_enrol, admin_recovery, admin_session, security
from ._html import _BASE_CSS, _FAVICON, _P, _RESPONSIVE_CSS
from .login import LOGIN_CSS, WRONG_CREDENTIALS, require_configured, set_session_cookie, strike, topbar
from .security import codes_page

router = APIRouter()
_log = logging.getLogger(__name__)

_ENROL_CSS = """
    .qr { align-self: center; background: #fff; padding: 10px; border-radius: 8px; line-height: 0; }
    .secret { font-family: ui-monospace, monospace; font-size: .85rem; color: var(--text); word-break: break-all;
      background: var(--bg); border: 1px solid var(--border); border-radius: 8px; padding: .45rem .6rem; }
    .hint { color: var(--text-2); font-size: .8rem; margin: 0; line-height: 1.45; }
"""


def _page(username: str, secret: str, error: str | None = None) -> str:
    uri = pyotp.TOTP(secret).provisioning_uri(name=username, issuer_name="renar")
    # dark modules on white in both schemes: scanners need the contrast
    qr = segno.make(uri).svg_inline(scale=4, dark="#000", light="#fff")
    error_html = f'<div class="login-error" role="alert">{html.escape(error)}</div>' if error else ""
    return f"""<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>Set up your authenticator &middot; renar admin</title>
  <link rel="icon" href="{_FAVICON}">
  <style>{_BASE_CSS}{LOGIN_CSS}{_ENROL_CSS}{_RESPONSIVE_CSS}</style>
</head>
<body>
  {topbar()}
  <main class="login-wrap">
    <form class="login-card" method="post" action="{_P}/enrol">
      <h1>Set up your authenticator</h1>
      {error_html}
      <p class="hint">Scan this with an authenticator app (Aegis, Google Authenticator, 1Password, …)
        for <strong>{html.escape(username)}</strong>, then type the code it shows.</p>
      <div class="qr">{qr}</div>
      <p class="hint">Can't scan? Type this key instead:</p>
      <div class="secret">{html.escape(secret)}</div>
      <label>Authenticator code
        <input name="code" autocomplete="one-time-code" inputmode="numeric" pattern="[0-9 ]{{6,7}}"
               maxlength="7" required autofocus>
      </label>
      <button class="login-btn" type="submit">Confirm</button>
    </form>
  </main>
</body>
</html>"""


def _enrolling(request: Request, db: Session) -> admin_session.AdminUser | None:
    admin = admin_session.read_any_session(request.cookies.get(admin_session.COOKIE_NAME), db)
    return admin if admin is not None and admin.stage == admin_session.STAGE_ENROL else None


def _rows(db: Session, user_id: int) -> tuple[AdminAccount, User]:
    return db.get(AdminAccount, user_id), db.get(User, user_id)


@router.get("/enrol", response_class=HTMLResponse, include_in_schema=False)
def enrol_page(request: Request, db: Session = Depends(get_db)):
    require_configured(db)
    admin = _enrolling(request, db)
    if admin is None:
        return RedirectResponse(f"{_P}/login", status_code=303)
    secret = admin.pending and admin_enrol.pending_secret(db, admin.user_id, admin.pending)
    if secret:
        return HTMLResponse(_page(admin.username, secret))
    # first visit: make the secret and keep it, sealed, in the session
    secret, pending = admin_enrol.begin_enrolment(db, admin.user_id)
    account, user = _rows(db, admin.user_id)
    response = HTMLResponse(_page(admin.username, secret), headers={"Cache-Control": "no-store"})
    token = admin_session.issue_account_session(
        account, user, admin_session.SessionKind(stage=admin_session.STAGE_ENROL, pending=pending)
    )
    set_session_cookie(response, request, token)
    return response


@router.post("/enrol", response_class=HTMLResponse, include_in_schema=False)
def enrol_submit(request: Request, code: str = Form(""), db: Session = Depends(get_db)):
    require_configured(db)
    admin = _enrolling(request, db)
    if admin is None or admin.pending is None:
        return RedirectResponse(f"{_P}/login", status_code=303)
    ip = security.client_ip(request)
    if not admin_enrol.finish_enrolment(db, admin.user_id, admin.pending, code):
        _log.warning("admin %s: authenticator set-up code refused ip=%s", admin.username, ip)
        strike(ip)
        secret = admin_enrol.pending_secret(db, admin.user_id, admin.pending)
        if secret is None:  # the session's secret no longer opens: start over
            return RedirectResponse(f"{_P}/login", status_code=303)
        return HTMLResponse(_page(admin.username, secret, error=WRONG_CREDENTIALS), status_code=401)
    account, user = _rows(db, admin.user_id)
    codes = admin_recovery.replace_codes(db, admin.user_id)
    response = HTMLResponse(codes_page(codes), headers={"Cache-Control": "no-store"})
    set_session_cookie(response, request, admin_session.issue_account_session(account, user))
    return response
