#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/07 14:30:55.891031
Revised: 2026/12/07 15:39:19.788724

The pieces the panel's own-account and form pages share (Security, recovery
codes, Phones, Legal notices): a card with a title bar and a padded body,
status and error notices, buttons, the code field, an empty state and
numbered steps. One stylesheet and a few helpers, so those pages look alike
and none of them drops text straight into a table card (``.card`` in
_html.py has no padding: it is made for tables).
"""

import html

PANEL_UI_CSS = """
    .pu-stack { max-width: 640px; display: flex; flex-direction: column; gap: 1.1rem; }
    .pu-stack .card { margin-bottom: 0; }
    .pu-body { padding: 1.15rem 1.5rem 1.3rem; display: flex; flex-direction: column; gap: .85rem; }
    .pu-body p { color: var(--text-2); font-size: .86rem; line-height: 1.55; margin: 0; }
    .pu-body strong { color: var(--text); }
    .pu-lead { color: var(--text); font-size: .95rem; font-weight: 600; margin: 0; }
    .pu-notice, .pu-error { border-radius: 8px; padding: .6rem .8rem; font-size: .82rem; line-height: 1.45; }
    .pu-notice { background: var(--surface-hi); border: 1px solid var(--border); color: var(--text); }
    .pu-error { background: var(--red-bg); border: 1px solid var(--red-line); color: var(--red); }
    .pu-row { display: flex; gap: .6rem; align-items: flex-end; flex-wrap: wrap; }
    .pu-field { display: flex; flex-direction: column; gap: .35rem; font-size: .74rem; color: var(--text-2);
      font-weight: 500; }
    .pu-code { background: var(--bg); border: 1px solid var(--border); color: var(--text); border-radius: 8px;
      padding: .55rem .7rem; width: 9.5rem; font: 600 1.05rem/1.2 ui-monospace, monospace; letter-spacing: .18em;
      text-align: center; }
    .pu-code:focus { outline: none; border-color: var(--accent); }
    .pu-body code { font: .82rem ui-monospace, monospace; background: var(--bg); color: var(--text);
      border: 1px solid var(--border-sub); border-radius: 5px; padding: .05rem .35rem; }
    .pu-btn, .pu-btn-ghost, .pu-btn-danger { border-radius: 8px; padding: .58rem 1rem; font-size: .85rem;
      font-weight: 650; line-height: 1.2; font-family: inherit; cursor: pointer; text-decoration: none;
      display: inline-flex; align-items: center; justify-content: center; gap: .4rem; white-space: nowrap; }
    .pu-btn { background: var(--accent); color: var(--bg); border: 1px solid var(--accent); }
    .pu-btn:hover { opacity: .9; }
    .pu-btn-ghost { background: none; color: var(--text); border: 1px solid var(--border); font-weight: 600; }
    .pu-btn-ghost:hover { background: var(--surface-hi); }
    .pu-btn-danger { background: none; color: var(--red); border: 1px solid var(--red-line); font-weight: 600;
      padding: .4rem .8rem; font-size: .8rem; }
    .pu-btn-danger:hover { background: var(--red-bg); }
    .pu-btn[disabled], .pu-btn[aria-disabled="true"] { opacity: .38; cursor: not-allowed; pointer-events: none; }
    .pu-actions { display: flex; gap: .5rem; flex-wrap: wrap; align-items: center; }
    .pu-empty { text-align: center; padding: 1.2rem .5rem .4rem; display: flex; flex-direction: column;
      align-items: center; gap: .35rem; }
    .pu-empty-icon { font-size: 1.9rem; line-height: 1; opacity: .8; }
    .pu-empty p { max-width: 24rem; }
    .pu-steps { margin: 0; padding: 0; list-style: none; counter-reset: step; display: flex; flex-direction: column;
      gap: .55rem; }
    .pu-steps li { counter-increment: step; display: flex; gap: .7rem; align-items: baseline; color: var(--text-2);
      font-size: .86rem; line-height: 1.5; }
    .pu-steps li::before { content: counter(step); flex: none; width: 1.45rem; height: 1.45rem; border-radius: 50%;
      background: var(--surface-hi); border: 1px solid var(--border); color: var(--text); font-size: .74rem;
      font-weight: 700; display: inline-flex; align-items: center; justify-content: center; }
    .pu-meter { height: 8px; border-radius: 9999px; background: var(--border-sub); overflow: hidden; }
    .pu-meter span { display: block; height: 100%; background: var(--green); border-radius: inherit; }
    .pu-meter.low span { background: var(--orange); }
    .pu-qr { align-self: center; background: #fff; padding: 12px; border-radius: 10px; line-height: 0; }
    .pu-list { display: flex; flex-direction: column; }
    .pu-item { display: flex; justify-content: space-between; align-items: center; gap: 1rem; padding: .7rem 0;
      border-bottom: 1px solid var(--border-sub); }
    .pu-item:first-child { padding-top: 0; }
    .pu-item:last-child { border-bottom: none; padding-bottom: 0; }
    .pu-item-name { color: var(--text); font-size: .9rem; font-weight: 600; }
    .pu-item-meta { color: var(--text-3); font-size: .76rem; margin-top: .15rem; }
"""


def card(title: str, body: str, *, aside: str = "") -> str:
    """A card with ``title`` in its bar (``aside``, already HTML, at the right)
    and ``body`` (HTML) in a padded column."""
    pill = f'<span class="pill">{aside}</span>' if aside else ""
    return f"""<section class="card">
      <div class="card-header"><span class="card-title">{html.escape(title)}</span>{pill}</div>
      <div class="pu-body">{body}</div>
    </section>"""


def notice(text: str) -> str:
    return f'<div class="pu-notice" role="status">{html.escape(text)}</div>' if text else ""


def error(text: str | None) -> str:
    return f'<div class="pu-error" role="alert">{html.escape(text)}</div>' if text else ""


def code_field(label: str = "Authenticator code") -> str:
    """The six-digit authenticator code input (digits only: recovery codes
    have their own page)."""
    return f"""<label class="pu-field">{html.escape(label)}
        <input class="pu-code" name="code" autocomplete="one-time-code" inputmode="numeric"
               pattern="[0-9 ]{{6,7}}" maxlength="7" placeholder="000000" required>
      </label>"""
