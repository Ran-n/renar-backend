#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/09 23:21:23.587996
Revised: 2026/12/15 08:03:30.759174

Admin sign-in, first step: username and password, for a renar account with a
role (see users/admin_login.py). A correct pair gets a short ``code`` session
and goes to the code step (login_code.py) when the account has an
authenticator, or an enrol session and the enrolment page (enrol.py) when it
has none yet: every admin signs in with one. A wrong pair re-renders the page
with one generic error and records an abuse strike for the IP, unless it is
in ``site_settings.exempt_ips``.
"""

import html
import logging
from dataclasses import dataclass
from urllib.parse import quote, unquote

from fastapi import APIRouter, Depends, Form, HTTPException, Request
from fastapi.responses import HTMLResponse, RedirectResponse, Response
from sqlalchemy.orm import Session

from ... import site_settings
from ...database import get_db
from ...models import AdminAccount, User
from ...users import admin_login, admin_session, security
from ._html import _BASE_CSS, _FAVICON, _LOGO_MARK_SVG, _P, _RESPONSIVE_CSS

router = APIRouter()
_log = logging.getLogger(__name__)

LOGIN_CSS = """
    .login-wrap { min-height: calc(100vh - 60px); display: flex; align-items: center; justify-content: center;
      padding: 1.5rem 1rem; }
    .login-card { width: 100%; max-width: 360px; background: var(--surface); border: 1px solid var(--border);
      border-radius: 12px; padding: 1.5rem 1.4rem; display: flex; flex-direction: column; gap: .9rem; }
    .login-card h1 { font-size: 1.05rem; font-weight: 650; color: var(--text); margin: 0; }
    .login-card label { display: flex; flex-direction: column; gap: .3rem; font-size: .74rem; color: var(--text-2); }
    .login-card input { background: var(--bg); border: 1px solid var(--border); color: var(--text);
      border-radius: 8px; padding: .55rem .7rem; font-size: .9rem; font-family: inherit; }
    .login-card input:focus { outline: none; border-color: var(--accent); }
    .login-error { background: var(--red-bg); border: 1px solid var(--red-line); color: var(--red);
      border-radius: 8px; padding: .5rem .7rem; font-size: .8rem; }
    .login-btn { background: var(--accent); color: var(--bg); border: none; border-radius: 8px;
      padding: .6rem; font-size: .88rem; font-weight: 650; cursor: pointer; font-family: inherit; }
    .login-btn:hover { opacity: .9; }
    .hint { color: var(--text-2); font-size: .8rem; margin: 0; line-height: 1.45; }
"""


def _has_control_character(text: str) -> bool:
    """A CR or LF (or any control character) can't go into a Location header."""
    return any(ord(c) < 32 or ord(c) == 127 for c in text)


def safe_next(target: str | None) -> str:
    """Only paths inside the admin panel; anything else (``//evil.com``,
    ``https://…``, a ``..`` segment, also percent-encoded as ``.%2e``) lands on
    the dashboard, so the login can't send the browser outside the panel."""
    if not target or not (target == _P or target.startswith(f"{_P}/")):
        return _P
    # Browsers resolve encoded dot segments too, so check the decoded path as well.
    for form in (target, unquote(target.split("?", 1)[0])):
        if "\\" in form or "/../" in f"{form}/" or "//" in form or _has_control_character(form):
            return _P
    return target


def login_url(next_path: str) -> str:
    return f"{_P}/login?next={quote(next_path, safe='')}"


def topbar() -> str:
    """The sign-in screens' topbar: the renar mark and the panel's name.
    One helper for the sign-in and the session-expired page, so the two
    can't drift apart."""
    return f"""<header class="topbar">
    <div class="logo mark" aria-hidden="true">{_LOGO_MARK_SVG}</div>
    <div class="brand">
      <span class="brand-name">Admin</span>
      <span class="brand-sub">renar</span>
    </div>
  </header>"""


def _page(*, username: str = "", next_path: str = _P, error: str | None = None) -> str:
    error_html = f'<div class="login-error" role="alert">{html.escape(error)}</div>' if error else ""
    return f"""<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>Sign in &middot; renar admin</title>
  <link rel="icon" href="{_FAVICON}">
  <style>{_BASE_CSS}{LOGIN_CSS}{_RESPONSIVE_CSS}</style>
</head>
<body>
  {topbar()}
  <main class="login-wrap">
    <form class="login-card" method="post" action="{_P}/login">
      <h1>Sign in</h1>
      {error_html}
      <input type="hidden" name="next" value="{html.escape(next_path)}">
      <label>Username
        <input name="username" autocomplete="username" required value="{html.escape(username)}">
      </label>
      <label>Password
        <input name="password" type="password" autocomplete="current-password" required>
      </label>
      <button class="login-btn" type="submit">Sign in</button>
    </form>
  </main>
</body>
</html>"""


WRONG_CREDENTIALS = "Wrong username or password."
TOO_MANY_PASSWORDS = "Too many wrong passwords for this account. Wait a few minutes and try again."
WRONG_CODE = "Wrong code."
# where a signed-in session that isn't a full one yet goes: its own sign-in step
STAGE_PAGES = {admin_session.STAGE_CODE: f"{_P}/login/code", admin_session.STAGE_ENROL: f"{_P}/enrol"}


def stage_target(stage: str, target: str) -> str:
    """Where a session at ``stage`` goes next: the code step carries ``target``
    along, enrolment always lands on its own page, a full session on ``target``."""
    if stage == admin_session.STAGE_CODE:
        return f"{STAGE_PAGES[admin_session.STAGE_CODE]}?next={quote(target, safe='')}"
    return STAGE_PAGES.get(stage, target)


NOT_CONFIGURED = "Admin panel not configured: grant an account a role with `uv run admin-grant <username> admin`"


def require_configured(db: Session) -> None:
    if not admin_session.panel_configured(db):
        raise HTTPException(
            status_code=503,
            detail=NOT_CONFIGURED,
        )


def set_session_cookie(response: Response, request: Request, token: str) -> None:
    response.set_cookie(
        admin_session.COOKIE_NAME,
        token,
        max_age=admin_session.SESSION_SECONDS,
        path=_P,
        httponly=True,
        samesite="strict",
        secure=security.request_scheme(request) == "https",
    )


@router.get("/login", response_class=HTMLResponse, include_in_schema=False)
def login_page(request: Request, next: str | None = None, db: Session = Depends(get_db)):
    require_configured(db)
    admin = admin_session.read_any_session(request.cookies.get(admin_session.COOKIE_NAME), db)
    if admin is not None:
        return RedirectResponse(stage_target(admin.stage, safe_next(next)), status_code=303)
    return HTMLResponse(_page(next_path=safe_next(next)))


def strike(ip: str) -> None:
    """Record a failed sign-in as an abuse strike (temp ban, permaban once it
    repeats), never for an exempt IP."""
    if ip in site_settings.current().exempt_ips:
        return
    count, until = security.strike_and_maybe_ban(ip, "admin login failed")
    if until is None:
        security.permaban_in_memory_at_least(ip, f"{count} repeated offenses: admin login failed")
    else:
        security.note_temp_ban(ip, until)
        _log.warning("BANNED %s until %d (offense #%d): admin login failed", ip, until, count)


@dataclass(frozen=True)
class _LoginForm:
    username: str
    password: str
    next: str


def _login_form(username: str = Form(""), password: str = Form(""), next: str = Form("")) -> _LoginForm:
    return _LoginForm(username, password, next)


def session_for(db: Session, sign_in: admin_login.SignIn) -> str:
    user, account = db.get(User, sign_in.user_id), db.get(AdminAccount, sign_in.user_id)
    return admin_session.issue_account_session(account, user, admin_session.SessionKind(stage=sign_in.stage))


@router.post("/login", response_class=HTMLResponse, include_in_schema=False)
def login_submit(request: Request, form: _LoginForm = Depends(_login_form), db: Session = Depends(get_db)):
    require_configured(db)
    ip = security.client_ip(request)
    target = safe_next(form.next)
    # Per account as well as per IP. Over the account-wide budget a wrong password is slowed, never refused.
    subject = security.admin_password_subject(form.username)
    if not security.reserve_password_attempt(subject, ip):
        _log.warning("admin password step under backoff ip=%s", ip)
        return HTMLResponse(_page(username=form.username, next_path=target, error=TOO_MANY_PASSWORDS), status_code=429)
    sign_in = admin_login.check_password(db, form.username, form.password)
    if sign_in is None:
        # not the typed username: a password lands in that field now and then
        _log.warning("admin login failed ip=%s", ip)
        security.note_login_failure(subject, db)
        strike(ip)
        return HTMLResponse(_page(username=form.username, next_path=target, error=WRONG_CREDENTIALS), status_code=401)
    security.note_login_success(subject, ip)
    if sign_in.stage == admin_session.STAGE_ENROL:
        _log.warning("admin %s signed in to set up an authenticator ip=%s", sign_in.username, ip)
    else:
        _log.info("admin %s passed the password step ip=%s", sign_in.username, ip)
    response = RedirectResponse(stage_target(sign_in.stage, target), status_code=303)
    set_session_cookie(response, request, session_for(db, sign_in))
    return response


@router.post("/logout", include_in_schema=False)
def logout(request: Request):
    response = RedirectResponse(f"{_P}/login", status_code=303)
    response.delete_cookie(
        admin_session.COOKIE_NAME,
        path=_P,
        httponly=True,
        samesite="strict",
        secure=security.request_scheme(request) == "https",
    )
    return response


def session_expired_page() -> str:
    return f"""<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>Session expired &middot; renar admin</title>
  <link rel="icon" href="{_FAVICON}">
  <style>{_BASE_CSS}{LOGIN_CSS}{_RESPONSIVE_CSS}</style>
</head>
<body>
  {topbar()}
  <main class="login-wrap">
    <div class="login-card">
      <h1>Session expired — sign in again</h1>
      <p style="color:var(--text-2);font-size:.85rem;margin:0">Nothing was changed. Sign in, then repeat the action.</p>
      <a class="login-btn" style="text-align:center;text-decoration:none" href="{_P}/login">Sign in</a>
    </div>
  </main>
</body>
</html>"""


def admins_only_page(needs_password: bool = False) -> str:
    """What a moderator sees on a page or action reserved for admins, or a
    phone's session on one that needs a password + code sign-in."""
    title = "Sign in with your password" if needs_password else "Admins only"
    text = (
        "This needs a sign-in with your password and authenticator code, not a paired phone."
        if needs_password
        else "Your role can't open this page or do this action."
    )
    return f"""<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>{title} &middot; renar admin</title>
  <link rel="icon" href="{_FAVICON}">
  <style>{_BASE_CSS}{LOGIN_CSS}{_RESPONSIVE_CSS}</style>
</head>
<body>
  {topbar()}
  <main class="login-wrap">
    <div class="login-card">
      <h1>{title}</h1>
      <p style="color:var(--text-2);font-size:.85rem;margin:0">{text} Nothing was changed.</p>
      <a class="login-btn" style="text-align:center;text-decoration:none" href="{_P}">Back to the panel</a>
    </div>
  </main>
</body>
</html>"""
