#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 09:57:51.068679
Revised: 2026/12/07 15:39:10.572008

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
from ._panel_ui import PANEL_UI_CSS, card, notice

router = APIRouter()
_log = logging.getLogger(__name__)

_ICON = "&#x2696;&#xFE0F;"
_CSS = (
    PANEL_UI_CSS
    + """
    .ln-facts { display: grid; grid-template-columns: repeat(3, 1fr); gap: .6rem; }
    .ln-fact { background: var(--bg); border: 1px solid var(--border-sub); border-radius: 8px; padding: .6rem .75rem; }
    .ln-fact span { display: block; color: var(--text-3); font-size: .68rem; text-transform: uppercase;
      letter-spacing: .06em; margin-bottom: .2rem; }
    .ln-fact strong { font-size: 1.15rem; font-variant-numeric: tabular-nums; }
    .ln-confirm { display: flex; gap: .55rem; align-items: center; color: var(--text); font-size: .86rem;
      cursor: pointer; }
    .ln-confirm input { width: 1rem; height: 1rem; accent-color: var(--accent); }
    form:has(.ln-confirm input:not(:checked)) .pu-btn { opacity: .38; cursor: not-allowed; }
    .ln-lang { border: 1px solid var(--border-sub); border-radius: 8px; background: var(--bg); }
    .ln-lang summary { cursor: pointer; padding: .6rem .8rem; color: var(--text); font-size: .86rem;
      display: flex; gap: .6rem; align-items: center; }
    .ln-lang summary .pill { text-transform: uppercase; }
    .ln-lang[open] summary { border-bottom: 1px solid var(--border-sub); }
    .ln-lang-body { padding: .7rem .8rem .8rem; display: flex; flex-direction: column; gap: .45rem; }
    .ln-label { color: var(--text-3); font-size: .7rem; text-transform: uppercase; letter-spacing: .06em;
      margin-top: .3rem; }
    .ln-preview { white-space: pre-wrap; background: var(--surface); border: 1px solid var(--border-sub);
      color: var(--text); border-radius: 8px; padding: .7rem .8rem; font-size: .82rem; line-height: 1.55; }
    @media (max-width: 560px) { .ln-facts { grid-template-columns: 1fr; } }
"""
)


def _outcome_html() -> str:
    o = legal_notices.last_outcome
    if o is None:
        return ""
    errors = f" {'; '.join(o.errors)}." if o.errors else ""
    return notice(
        f"Last run: {o.recorded} accounts told ({o.notified} in the app), "
        f"{o.emailed} e-mails sent, {o.email_failed} failed.{errors}"
    )


def _previews() -> str:
    applies_on = datetime.now(UTC).date() + timedelta(days=legal_notices.NOTICE_DAYS)
    parts = []
    for i, code in enumerate(TEXTS):
        m = legal_notices.message(code, "username", applies_on)
        parts.append(
            f"""<details class="ln-lang"{" open" if i == 0 else ""}>
              <summary><span class="pill">{code}</span>{html.escape(m.subject)}</summary>
              <div class="ln-lang-body">
                <div class="ln-label">E-mail</div><div class="ln-preview">{html.escape(m.text)}</div>
                <div class="ln-label">In the app: {html.escape(m.title)}</div>
                <div class="ln-preview">{html.escape(m.body)}</div>
              </div></details>"""
        )
    return "".join(parts)


def _send_card(db: Session, note: str) -> str:
    to_tell, due = legal_notices.to_tell(db), legal_notices.emails_due(db)
    body = f"""{notice(note)}{_outcome_html()}
      <div class="ln-facts">
        <div class="ln-fact"><span>Texts dated</span><strong>{legal_notices.DOCUMENT_DATE.isoformat()}</strong></div>
        <div class="ln-fact"><span>Accounts to tell</span><strong>{to_tell}</strong></div>
        <div class="ln-fact"><span>E-mails due</span><strong>{due}</strong></div>
      </div>
      <p>Accounts created before then and not told yet: <strong>{to_tell}</strong>. Each is told once, in its
        language, in the app (not banned accounts) and by e-mail (confirmed addresses). The texts apply to it
        {legal_notices.NOTICE_DAYS} days after. A failed e-mail is tried again on the next send.</p>
      <form class="pu-row" method="post" action="{_P}/legal-notices/send" style="align-items:center">
        <label class="ln-confirm"><input type="checkbox" name="confirm" value="yes" required>
          The owner approved this text</label>
        <button class="pu-btn" type="submit">Send</button>
      </form>"""
    return card("Send the notice", body, aside=f"{to_tell} to tell")


def _page(db: Session, note: str = "") -> str:
    preview = card("Preview", f"<p>What each account gets, in its language.</p>{_previews()}", aside=str(len(TEXTS)))
    return admin_document(
        "Legal notices", _ICON, f'<div class="pu-stack">{_send_card(db, note)}{preview}</div>', extra_css=_CSS
    )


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
