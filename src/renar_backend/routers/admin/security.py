#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/30 23:19:29.211065
Revised: 2026/12/07 15:39:10.882416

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
from ._panel_ui import PANEL_UI_CSS, card, code_field, notice
from ._panel_ui import error as error_html
from .login import WRONG_CODE, strike

router = APIRouter()
_log = logging.getLogger(__name__)

_ICON = "&#x1F511;"
_CSS = (
    PANEL_UI_CSS
    + """
    .rc-codes { list-style: none; margin: 0; padding: 0; display: grid; grid-template-columns: repeat(2, 1fr);
      gap: .5rem; }
    .rc-codes li { display: flex; align-items: center; gap: .65rem; background: var(--bg);
      border: 1px solid var(--border-sub); border-radius: 8px; padding: .55rem .75rem; }
    .rc-n { color: var(--text-3); font-size: .72rem; font-variant-numeric: tabular-nums; min-width: 1.1rem;
      text-align: right; }
    .rc-codes li span:last-child { font: 600 1rem/1.2 ui-monospace, monospace; letter-spacing: .06em;
      color: var(--text); user-select: all; }
    .rc-status { color: var(--green); font-size: .8rem; min-height: 1.1em; }
    .rc-ack { display: flex; gap: .55rem; align-items: center; color: var(--text); font-size: .86rem;
      cursor: pointer; }
    .rc-ack input { width: 1rem; height: 1rem; accent-color: var(--accent); }
    .pu-body:has(.rc-ack input:not(:checked)) .rc-done { opacity: .38; pointer-events: none; cursor: not-allowed; }
    @media (max-width: 480px) { .rc-codes { grid-template-columns: 1fr; } }
    @media print {
      .topbar, .pu-actions, .rc-ack, .rc-done, .rc-status, .pill { display: none !important; }
      .card { border: none; }
    }
"""
)

_CODES_SCRIPT = """<script>
(() => {
  const codes = [...document.querySelectorAll('.rc-codes li span:last-child')].map(s => s.textContent);
  const text = 'renar admin recovery codes\\nEach one signs you in once.\\n\\n'
    + codes.map((c, i) => (i + 1) + '. ' + c).join('\\n') + '\\n';
  const status = document.querySelector('.rc-status');
  const say = (msg) => { status.textContent = msg; };
  document.getElementById('rc-copy').addEventListener('click', async () => {
    try { await navigator.clipboard.writeText(text); say('Copied all ' + codes.length + ' codes.'); }
    catch (e) { say('Copy failed: select the codes and copy them by hand.'); }
  });
  document.getElementById('rc-download').addEventListener('click', () => {
    const link = document.createElement('a');
    link.href = URL.createObjectURL(new Blob([text], {type: 'text/plain'}));
    link.download = 'renar-recovery-codes.txt';
    link.click();
    URL.revokeObjectURL(link.href);
    say('Saved renar-recovery-codes.txt.');
  });
  document.getElementById('rc-print').addEventListener('click', () => window.print());
})();
</script>"""


def codes_page(codes: list[str], next_path: str = _P) -> str:
    """The new codes, shown this once: copy, download or print them, tick that
    they are saved, and go on."""
    items = "".join(
        f'<li><span class="rc-n">{i}</span><span>{html.escape(code)}</span></li>' for i, code in enumerate(codes, 1)
    )
    body = f"""<p class="pu-lead">Save these {len(codes)} codes somewhere safe</p>
      <p>If you lose your authenticator, each code signs you in once in its place. This is the only time they
        are shown: a password manager is the best place for them.</p>
      <ol class="rc-codes">{items}</ol>
      <div class="pu-actions">
        <button class="pu-btn-ghost" type="button" id="rc-copy">Copy all</button>
        <button class="pu-btn-ghost" type="button" id="rc-download">Download .txt</button>
        <button class="pu-btn-ghost" type="button" id="rc-print">Print</button>
        <span class="rc-status" aria-live="polite"></span>
      </div>
      <label class="rc-ack"><input type="checkbox"> I have saved them somewhere safe</label>
      <div class="pu-actions"><a class="pu-btn rc-done" href="{html.escape(next_path)}">I saved them</a></div>"""
    page = admin_document(
        "Recovery codes",
        _ICON,
        f'<div class="pu-stack">{card("Recovery codes", body, aside="shown once")}</div>',
        extra_css=_CSS,
    )
    return page.replace("</body>", f"{_CODES_SCRIPT}\n</body>", 1)


def _recovery_card(db: Session, admin: AdminUser, error: str | None, *, used: bool) -> str:
    left, total = admin_recovery.codes_left(db, admin.user_id), admin_recovery.CODES_PER_ACCOUNT
    used_note = notice(f"You signed in with a recovery code. {left} left.") if used else ""
    low = left <= 3
    warning = notice("You are running low: make new codes now.") if low and not used else ""
    body = f"""{used_note}{warning}{error_html(error)}
      <p>Recovery codes left: <strong>{left}</strong> of {total}.</p>
      <div class="pu-meter{" low" if low else ""}" role="img" aria-label="{left} of {total} left">
        <span style="width:{100 * left // total}%"></span></div>
      <p>Each code signs you in once if you lose your authenticator. New codes replace all the old ones; type a
        code from your authenticator to make them.</p>
      <form class="pu-row" method="post" action="{_P}/security/recovery-codes">
        {code_field()}
        <button class="pu-btn" type="submit">New recovery codes</button>
      </form>"""
    return card("Recovery codes", body, aside=f"{left} of {total}")


def _authenticator_card(admin: AdminUser) -> str:
    body = f"""<p>On. Every sign-in asks for its code after your password, and pairing a phone or making new
        recovery codes asks for one too.</p>
      <p>Lost it? Sign in with a recovery code. To set up a new one, run
        <code>uv run admin-reset-totp {html.escape(admin.username)}</code> on the server: the next sign-in shows a
        new QR code.</p>"""
    return card("Authenticator", body, aside="on")


def _security_page(db: Session, admin: AdminUser, *, error: str | None = None, used: bool = False) -> str:
    body = f'<div class="pu-stack">{_recovery_card(db, admin, error, used=used)}{_authenticator_card(admin)}</div>'
    return admin_document("Security", _ICON, body, extra_css=_CSS)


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
        return HTMLResponse(_security_page(db, admin, error=WRONG_CODE), status_code=401)
    return HTMLResponse(
        codes_page(admin_recovery.replace_codes(db, admin.user_id)), headers={"Cache-Control": "no-store"}
    )
