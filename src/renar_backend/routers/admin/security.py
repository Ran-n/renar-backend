#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/30 23:19:29.211065
Revised: 2026/12/01 10:28:41.570792

The signed-in admin's own Security page: how many recovery codes are left,
and "New recovery codes", which asks for a current authenticator code and
replaces them all (users/admin_recovery.py). The same codes page closes the
authenticator set-up (enrol.py), shown once with "I saved them".
"""

import html
import logging

from fastapi import APIRouter, Depends, Form, Request
from fastapi.responses import HTMLResponse
from sqlalchemy.orm import Session

from ...database import get_db
from ...models import AdminAccount
from ...users import admin_login, admin_recovery, security
from ...users.admin_session import AdminUser
from ...users.auth import require_admin as _require_admin
from ._guard import require_strong
from ._html import _P, admin_document
from .login import WRONG_CREDENTIALS, strike

router = APIRouter()
_log = logging.getLogger(__name__)

_ICON = "&#x1F511;"
_CSS = """
    .codes { display: grid; grid-template-columns: repeat(2, max-content); gap: .4rem 1.6rem;
      font-family: ui-monospace, monospace; font-size: .95rem; color: var(--text); margin: .8rem 0 1rem; }
    .sec-card { max-width: 520px; }
    .sec-card p { color: var(--text-2); font-size: .85rem; line-height: 1.5; margin: 0 0 .7rem; }
    .sec-card form { display: flex; gap: .5rem; align-items: flex-end; flex-wrap: wrap; }
    .sec-card label { display: flex; flex-direction: column; gap: .3rem; font-size: .74rem; color: var(--text-2); }
    .sec-card input { background: var(--bg); border: 1px solid var(--border); color: var(--text);
      border-radius: 8px; padding: .5rem .65rem; font-size: .9rem; font-family: inherit; width: 9rem; }
    .sec-error { background: var(--red-bg); border: 1px solid var(--red-line); color: var(--red);
      border-radius: 8px; padding: .5rem .7rem; font-size: .8rem; margin-bottom: .7rem; }
    .sec-note { background: var(--surface-hi); border: 1px solid var(--border); color: var(--text);
      border-radius: 8px; padding: .5rem .7rem; font-size: .8rem; margin-bottom: .7rem; }
    .sec-btn { background: var(--accent); color: var(--bg); border: none; border-radius: 8px; padding: .55rem .9rem;
      font-size: .85rem; font-weight: 650; cursor: pointer; font-family: inherit; text-decoration: none; }
"""


def codes_page(codes: list[str], next_path: str = _P) -> str:
    """The new codes, shown this once, and the way on."""
    items = "".join(f"<span>{html.escape(code)}</span>" for code in codes)
    body = f"""<section class="card sec-card">
      <p><strong>Save these recovery codes now.</strong> Each one signs you in once, in place of an
        authenticator code, if you lose your phone. They won't be shown again.</p>
      <div class="codes">{items}</div>
      <a class="sec-btn" href="{html.escape(next_path)}">I saved them</a>
    </section>"""
    return admin_document("Recovery codes", _ICON, body, _CSS)


def _security_page(db: Session, admin: AdminUser, *, error: str | None = None, used: bool = False) -> str:
    left = admin_recovery.codes_left(db, admin.user_id)
    error_html = f'<div class="sec-error" role="alert">{html.escape(error)}</div>' if error else ""
    note = f'<div class="sec-note" role="status">You signed in with a recovery code. {left} left.</div>' if used else ""
    body = f"""<section class="card sec-card">
      {note}{error_html}
      <p>Recovery codes left: <strong>{left}</strong> of {admin_recovery.CODES_PER_ACCOUNT}.</p>
      <p>New codes replace all the old ones. Type a code from your authenticator to make them.</p>
      <form method="post" action="{_P}/security/recovery-codes">
        <label>Authenticator code
          <input name="code" autocomplete="one-time-code" inputmode="numeric" pattern="[0-9 ]{{6,7}}"
                 maxlength="7" required>
        </label>
        <button class="sec-btn" type="submit">New recovery codes</button>
      </form>
    </section>"""
    return admin_document("Security", _ICON, body, _CSS)


@router.get("/security", response_class=HTMLResponse, include_in_schema=False)
def security_page(request: Request, used: int = 0, _: str = Depends(_require_admin), db: Session = Depends(get_db)):
    return HTMLResponse(_security_page(db, request.state.admin, used=bool(used)))


@router.post("/security/recovery-codes", response_class=HTMLResponse, include_in_schema=False)
def new_recovery_codes(
    request: Request,
    code: str = Form(""),
    _: str = Depends(_require_admin),
    __: None = Depends(require_strong),
    db: Session = Depends(get_db),
):
    admin: AdminUser = request.state.admin
    account = db.get(AdminAccount, admin.user_id)
    if not admin_login.use_authenticator_code(db, account, code):
        ip = security.client_ip(request)
        _log.warning("admin %s: new recovery codes refused, wrong authenticator code ip=%s", admin.username, ip)
        strike(ip)
        return HTMLResponse(_security_page(db, admin, error=WRONG_CREDENTIALS), status_code=401)
    return HTMLResponse(
        codes_page(admin_recovery.replace_codes(db, admin.user_id)), headers={"Cache-Control": "no-store"}
    )
