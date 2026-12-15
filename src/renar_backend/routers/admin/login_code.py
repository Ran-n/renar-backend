#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/07 14:16:43.717531
Revised: 2026/12/14 03:52:47.790947

Admin sign-in, second step: the authenticator code (or one recovery code) of
an account that passed the password step (login.py) and has an authenticator.

Only a ``code`` session opens it: one the password step issued minutes ago
(users/admin_session.py). A correct code turns it into a full session; a
wrong one re-renders the page with one generic error and records an abuse
strike, like a wrong password. Without a ``code`` session it sends the
browser back to the password step.
"""

import html
import logging

from fastapi import APIRouter, Depends, Form, Request
from fastapi.responses import HTMLResponse, RedirectResponse
from sqlalchemy.orm import Session

from ...database import get_db
from ...users import admin_login, admin_session, authenticator, security
from ._html import _BASE_CSS, _FAVICON, _P, _RESPONSIVE_CSS
from .login import LOGIN_CSS, WRONG_CODE, require_configured, safe_next, session_for, set_session_cookie, strike, topbar

router = APIRouter()
_log = logging.getLogger(__name__)

_CODE_CSS = """
    .login-card .code-input { font: 600 1.05rem ui-monospace, monospace; letter-spacing: .12em; text-align: center; }
    .link-btn { align-self: flex-start; background: none; border: none; padding: 0; color: var(--text-2);
      font: inherit; font-size: .8rem; text-decoration: underline; cursor: pointer; }
"""


def _page(username: str, next_path: str, error: str | None = None) -> str:
    error_html = f'<div class="login-error" role="alert">{html.escape(error)}</div>' if error else ""
    return f"""<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>Authenticator code &middot; renar admin</title>
  <link rel="icon" href="{_FAVICON}">
  <style>{_BASE_CSS}{LOGIN_CSS}{_CODE_CSS}{_RESPONSIVE_CSS}</style>
</head>
<body>
  {topbar()}
  <main class="login-wrap">
    <form class="login-card" method="post" action="{_P}/login/code">
      <h1>Authenticator code</h1>
      {error_html}
      <p class="hint">Type the code your authenticator app shows for <strong>{html.escape(username)}</strong>,
        or one of your recovery codes.</p>
      <input type="hidden" name="next" value="{html.escape(next_path)}">
      <label>Code
        <input class="code-input" name="code" autocomplete="one-time-code" maxlength="14" required autofocus
               spellcheck="false" autocapitalize="off">
      </label>
      <button class="login-btn" type="submit">Sign in</button>
      <button class="link-btn" type="submit" formaction="{_P}/logout" formnovalidate>Sign in as someone else</button>
    </form>
  </main>
</body>
</html>"""


def _waiting_for_code(request: Request, db: Session) -> admin_session.AdminUser | None:
    admin = admin_session.read_any_session(request.cookies.get(admin_session.COOKIE_NAME), db)
    return admin if admin is not None and admin.stage == admin_session.STAGE_CODE else None


@router.get("/login/code", response_class=HTMLResponse, include_in_schema=False)
def code_page(request: Request, next: str | None = None, db: Session = Depends(get_db)):
    require_configured(db)
    admin = _waiting_for_code(request, db)
    if admin is None:
        return RedirectResponse(f"{_P}/login", status_code=303)
    return HTMLResponse(_page(admin.username, safe_next(next)))


TOO_MANY_CODES = "Too many wrong codes for this account. Wait a few minutes and try again."
JUST_USED = "That code was just used. Wait for the next one in your authenticator app."


@router.post("/login/code", response_class=HTMLResponse, include_in_schema=False)
def code_submit(request: Request, code: str = Form(""), next: str = Form(""), db: Session = Depends(get_db)):
    require_configured(db)
    admin = _waiting_for_code(request, db)
    if admin is None:
        return RedirectResponse(f"{_P}/login", status_code=303)
    ip = security.client_ip(request)
    target = safe_next(next)
    # Per account as well as per IP: whoever has the password can't spread code guesses over many addresses.
    subject = security.authenticator_code_subject(admin.user_id)
    guess = security.reserve_guess(subject, ip)
    if guess is None:
        _log.warning("admin %s: code step under backoff ip=%s", admin.username, ip)
        return HTMLResponse(_page(admin.username, target, error=TOO_MANY_CODES), status_code=429)
    sign_in = admin_login.check_code(db, admin.user_id, code)
    if sign_in is authenticator.CodeCheck.REUSED:
        # Right but already used (a second sign-in within the same 30 s): it proves the secret, so no strike.
        _log.warning("admin %s: sign-in code reused ip=%s", admin.username, ip)
        security.refund_guess(guess)
        return HTMLResponse(_page(admin.username, target, error=JUST_USED), status_code=401)
    if sign_in is authenticator.CodeCheck.WRONG:
        _log.warning("admin %s: sign-in code refused ip=%s", admin.username, ip)
        security.note_login_failure(subject, db)
        strike(ip)
        return HTMLResponse(_page(admin.username, target, error=WRONG_CODE), status_code=401)
    security.note_login_success(subject, ip)
    if sign_in.recovery_left is not None:
        _log.warning("admin %s signed in with a recovery code ip=%s", sign_in.username, ip)
        target = f"{_P}/security?used=1"  # shows how many codes are left
    else:
        _log.info("admin %s signed in ip=%s", sign_in.username, ip)
    response = RedirectResponse(target, status_code=303)
    set_session_cookie(response, request, session_for(db, sign_in))
    return response
