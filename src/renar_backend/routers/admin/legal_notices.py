#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 09:57:51.068679
Revised: 2026/12/01 10:28:41.478188

Legal notices: how many accounts still have to be told that the legal texts
changed, a preview of the notice in every language, and the button that
sends it (legal_notices.py). Admins only, from a session that typed the
password and a code (not a paired phone), with a box ticked to confirm.

The send runs after the answer, in the background; reloading the page shows
the counts going down and the last run's outcome.
"""

import html
import logging
from datetime import UTC, datetime, timedelta

from fastapi import APIRouter, BackgroundTasks, Depends, Form, Request
from fastapi.responses import HTMLResponse, RedirectResponse
from sqlalchemy.orm import Session

from ... import legal_notices
from ...database import SessionLocal, get_db
from ...legal_notice_texts import TEXTS
from ...users.auth import require_admin as _require_admin
from ._guard import require_strong
from ._html import _P, admin_document

router = APIRouter()
_log = logging.getLogger(__name__)

_ICON = "&#x2696;&#xFE0F;"
_CSS = """
    .ln-card { max-width: 720px; margin-bottom: 1rem; }
    .ln-card p { color: var(--text-2); font-size: .85rem; line-height: 1.5; margin: 0 0 .7rem; }
    .ln-card strong { color: var(--text); }
    .ln-card form { display: flex; gap: .8rem; align-items: center; flex-wrap: wrap; }
    .ln-card label { font-size: .85rem; color: var(--text); display: flex; gap: .4rem; align-items: center; }
    .ln-btn { background: var(--accent); color: var(--bg); border: none; border-radius: 8px; padding: .55rem .9rem;
      font-size: .85rem; font-weight: 650; cursor: pointer; font-family: inherit; }
    .ln-preview { white-space: pre-wrap; background: var(--bg); border: 1px solid var(--border); color: var(--text);
      border-radius: 8px; padding: .7rem .8rem; font-size: .82rem; line-height: 1.5; margin: .3rem 0 .9rem; }
    .ln-note { background: var(--surface-hi); border: 1px solid var(--border); color: var(--text);
      border-radius: 8px; padding: .5rem .7rem; font-size: .8rem; margin-bottom: .7rem; }
"""


def _outcome_html() -> str:
    o = legal_notices.last_outcome
    if o is None:
        return ""
    errors = f" {html.escape('; '.join(o.errors))}." if o.errors else ""
    return (
        f'<div class="ln-note" role="status">Last run: {o.recorded} accounts told ({o.notified} in the app), '
        f"{o.emailed} e-mails sent, {o.email_failed} failed.{errors}</div>"
    )


def _previews() -> str:
    applies_on = datetime.now(UTC).date() + timedelta(days=legal_notices.NOTICE_DAYS)
    parts = []
    for code in TEXTS:
        m = legal_notices.message(code, "username", applies_on)
        parts.append(
            f"<p><strong>{code}</strong> &middot; {html.escape(m.subject)}</p>"
            f'<div class="ln-preview">{html.escape(m.text)}</div>'
            f"<p>In the app: <strong>{html.escape(m.title)}</strong></p>"
            f'<div class="ln-preview">{html.escape(m.body)}</div>'
        )
    return "".join(parts)


def _page(db: Session, note: str = "") -> str:
    to_tell, due = legal_notices.to_tell(db), legal_notices.emails_due(db)
    note_html = f'<div class="ln-note" role="status">{html.escape(note)}</div>' if note else ""
    body = f"""<section class="card ln-card">{note_html}{_outcome_html()}
      <p>Texts dated <strong>{legal_notices.DOCUMENT_DATE.isoformat()}</strong>. Accounts created before then and not
        told yet: <strong>{to_tell}</strong>. E-mails still due: <strong>{due}</strong>.</p>
      <p>Each account is told once, in its language, in the app (not banned accounts) and by e-mail (confirmed
        addresses). The texts apply to it {legal_notices.NOTICE_DAYS} days after. A failed e-mail is tried again
        on the next send.</p>
      <form method="post" action="{_P}/legal-notices/send">
        <label><input type="checkbox" name="confirm" value="yes" required> The owner approved this text</label>
        <button class="ln-btn" type="submit">Send</button>
      </form>
    </section>
    <section class="card ln-card"><p><strong>Preview</strong></p>{_previews()}</section>"""
    return admin_document("Legal notices", _ICON, body, _CSS)


@router.get("/legal-notices", response_class=HTMLResponse, include_in_schema=False)
def legal_notices_page(_: str = Depends(_require_admin), db: Session = Depends(get_db)):
    return HTMLResponse(_page(db))


def _send_in_background() -> None:
    with SessionLocal() as db:
        legal_notices.send_all(db)


@router.post("/legal-notices/send", include_in_schema=False)
def send_legal_notices(
    request: Request,
    background: BackgroundTasks,
    confirm: str = Form(""),
    admin: str = Depends(_require_admin),
    __: None = Depends(require_strong),
    db: Session = Depends(get_db),
):
    if confirm != "yes":
        return HTMLResponse(_page(db, "Tick the box to confirm the text was approved."), status_code=422)
    _log.warning("admin %s started sending the legal notices", admin)
    background.add_task(_send_in_background)
    return RedirectResponse(f"{_P}/legal-notices", status_code=303)
