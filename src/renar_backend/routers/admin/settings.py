#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/07/17 00:00:00.000000
Revised: 2026/12/26 03:30:40.441707

Admin site-settings page: view and save registration mode, rate limits, and
abuse thresholds. Periodic-task toggles/intervals live on their own page
(routers/admin/periodic_tasks.py); premium feature toggles live on their own
page too (routers/admin/premium.py).
"""

# File-size reason: the admin page module keeps its markup helpers together until
# the admin pages are split by domain (BACKLOG B27).

import html
import logging
from typing import Annotated

from fastapi import APIRouter, Depends, Form, Query
from fastapi.responses import HTMLResponse, RedirectResponse
from sqlalchemy.orm import Session

from ... import site_settings_edit
from ...config import settings
from ...database import get_db
from ...models import SiteSettings
from ...refusal import ActionRefused
from ...site_settings import get_site_settings
from ...users.auth import require_admin as _require_admin
from ._about import ABOUT_CSS, about_card
from ._html import (
    _BASE_CSS,
    _FAVICON,
    _P,
    _PAGE_CSS,
    _RESPONSIVE_CSS,
    _SWITCH_CSS,
    _logout_button,
    toggle_switch,
)
from ._settings_form import BOUNDS, SENDER_ADDRESS_MAX, SENDER_NAME_MAX, SettingsPageForm, log_changes

router = APIRouter()
_log = logging.getLogger(__name__)

_SETTINGS_CSS = """
    .flash-banner {
      display: flex; align-items: center; gap: .5rem;
      background: var(--green-bg); border: 1px solid var(--green-line); color: var(--green);
      border-radius: 10px; padding: .65rem 1rem; margin-bottom: 1.25rem;
      font-size: .82rem; font-weight: 500;
    }
    .flash-banner.refused { background: var(--red-bg); border-color: var(--red-line); color: var(--red); }
    .status-row { display: flex; gap: .75rem; margin-bottom: 1.5rem; flex-wrap: wrap; }
    .status-chip {
      display: flex; align-items: center; gap: .55rem;
      background: var(--surface); border: 1px solid var(--border); border-radius: 10px;
      padding: .6rem .9rem;
    }
    .status-chip-label { font-size: .72rem; color: var(--text-2); }
    .status-dot { width: 8px; height: 8px; border-radius: 50%; flex-shrink: 0; }
    .status-chip-value { font-size: .82rem; font-weight: 600; }

    .settings-section {
      background: var(--surface); border: 1px solid var(--border);
      border-radius: 12px; padding: 1.1rem 1.25rem; margin-bottom: 1.25rem;
    }
    .settings-title {
      display: flex; align-items: center; gap: .5rem;
      font-size: .82rem; font-weight: 600; color: var(--text); margin-bottom: .9rem;
    }
    .settings-title .icon { font-size: 1rem; line-height: 1; }
    .toggle-row {
      display: flex; align-items: flex-start; gap: .8rem;
      padding: .5rem 0; border-bottom: 1px solid var(--border-sub);
    }
    .toggle-row:last-of-type { border-bottom: none; }
    .toggle-copy { display: flex; flex-direction: column; gap: .1rem; }
    .toggle-label { font-size: .84rem; color: var(--text); font-weight: 500; }
    .toggle-desc { font-size: .72rem; color: var(--text-3); }

    .settings-grid {
      display: grid; grid-template-columns: repeat(auto-fit, minmax(220px, 1fr));
      gap: .5rem .75rem; margin-bottom: .9rem;
    }
    .settings-field { display: flex; flex-direction: column; gap: .3rem; }
    .settings-field label {
      font-size: .72rem; color: var(--text-2); font-weight: 500;
      text-transform: uppercase; letter-spacing: .04em;
    }
    .settings-field input[type=number] {
      background: var(--bg); border: 1px solid var(--border); color: var(--text);
      border-radius: 7px; padding: .35rem .6rem; font-size: .82rem; font-family: inherit;
      width: 100%;
    }
    .settings-field input[type=number]:focus { outline: none; border-color: var(--accent); }
    .settings-field input[type=text], .settings-field input[type=email] {
      background: var(--bg); border: 1px solid var(--border); color: var(--text);
      border-radius: 7px; padding: .35rem .6rem; font-size: .82rem; font-family: inherit;
      width: 100%;
    }
    .settings-field input[type=text]:focus, .settings-field input[type=email]:focus {
      outline: none; border-color: var(--accent);
    }
    .settings-hint { font-size: .76rem; color: var(--text-2); margin-top: .5rem; line-height: 1.5; }
    .settings-hint a { color: var(--accent); }
    .settings-warning {
      font-size: .72rem; color: var(--red); margin-top: .5rem;
    }
    .settings-save {
      background: var(--accent); border: 1px solid var(--accent); color: var(--bg);
      border-radius: 7px; padding: .5rem 1.3rem; font-size: .82rem; font-weight: 600;
      cursor: pointer; font-family: inherit;
    }
    .settings-save:hover { filter: brightness(1.08); }

    /* Exempt-IPs tag input: pills + a bare text field sharing one bordered
       box, mirrored into a hidden comma-separated input for form submit. */
    .tag-input {
      display: flex; flex-wrap: wrap; align-items: center; gap: .4rem;
      background: var(--bg); border: 1px solid var(--border); border-radius: 7px;
      padding: .4rem .5rem; min-height: 2.3rem;
    }
    .tag-input:focus-within { border-color: var(--accent); }
    .tag-pill {
      display: inline-flex; align-items: center; gap: .3rem;
      background: var(--accent-bg); border: 1px solid var(--accent); color: var(--accent);
      border-radius: 9999px; padding: .15rem .4rem .15rem .65rem; font-size: .78rem; font-weight: 600;
      font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace; white-space: nowrap;
    }
    .tag-remove {
      background: transparent; border: none; color: inherit; cursor: pointer;
      font-size: .95rem; line-height: 1; padding: 0 .15rem; font-family: inherit;
    }
    .tag-remove:hover { color: var(--text); }
    .tag-input input[type=text] {
      flex: 1 1 140px; min-width: 140px; background: transparent; border: none; color: var(--text);
      font-size: .82rem; font-family: inherit; padding: .25rem 0;
    }
    .tag-input input[type=text]:focus { outline: none; }
"""


def _number_field(ss: SiteSettings, name: str, label: str) -> str:
    low, high = BOUNDS[name]
    low = min(low, getattr(ss, name))  # a stored value below the minimum must not stop the browser's submit
    return (
        f'<div class="settings-field"><label for="{name}">{label}</label>'
        f'<input type="number" id="{name}" name="{name}" value="{getattr(ss, name)}"'
        f' min="{low}" max="{high}" required></div>'
    )


def _toggle(ss: SiteSettings, name: str, label: str, *, desc: str) -> str:
    checked = "checked" if getattr(ss, name) else ""
    return f"""
        <div class="toggle-row">
          {toggle_switch(f'name="{name}" id="{name}" value="1" aria-describedby="{name}_desc" {checked}', label)}
          <div class="toggle-copy">
            <span class="toggle-label">{label}</span>
            <span class="toggle-desc" id="{name}_desc">{desc}</span>
          </div>
        </div>"""


_SAVED_FLASH = '<div class="flash-banner">&#x2713; Settings saved &mdash; new values take effect immediately.</div>'


def _refused_flash(refused: ActionRefused) -> str:
    """The banner over the settings as they are stored, after a save that changed nothing."""
    reason = _STALE_REASON if refused.detail == site_settings_edit.STALE else html.escape(refused.detail)
    return f'<div class="flash-banner refused" role="alert">&#x26A0; Nothing was saved. {reason}</div>'


# The page that shows this already holds the newer settings: no reload is needed.
_STALE_REASON = "The settings changed after you opened the page. It now shows the current ones: make your change again."

_SETTINGS_SCRIPT = """  <script>
    // Tag input: pills for each existing entry plus a bare text field in the
    // same bordered box; Enter/comma commits the typed value as a new pill,
    // Backspace on an empty field drops the last pill. The hidden input
    // (what the form actually submits) is kept in sync as a comma-separated
    // list on every add/remove, same shape the backend already parses.
    // Shared by every tag-style field on this page (exempt IPs, Turnstile
    // dev hostnames) — one binding per field, same behavior everywhere.
    function bindTagInput(prefix) {
      var container = document.getElementById(prefix + '_tags');
      var hidden = document.getElementById(prefix);
      var input = document.getElementById(prefix + '_input');

      function syncHidden() {
        var values = Array.from(container.querySelectorAll('.tag-pill')).map(function (p) {
          return p.dataset.value;
        });
        hidden.value = values.join(', ');
      }

      function bindRemove(btn) {
        btn.addEventListener('click', function () {
          btn.closest('.tag-pill').remove();
          syncHidden();
        });
      }
      container.querySelectorAll('.tag-remove').forEach(bindRemove);

      function addPill(value) {
        value = value.trim();
        if (!value) return;
        var dup = Array.from(container.querySelectorAll('.tag-pill'))
          .some(function (p) { return p.dataset.value === value; });
        if (dup) return;
        var pill = document.createElement('span');
        pill.className = 'tag-pill';
        pill.dataset.value = value;
        pill.appendChild(document.createTextNode(value));
        var rm = document.createElement('button');
        rm.type = 'button';
        rm.className = 'tag-remove';
        rm.setAttribute('aria-label', 'Remove ' + value);
        rm.textContent = '×';
        bindRemove(rm);
        pill.appendChild(rm);
        container.insertBefore(pill, input);
        syncHidden();
      }

      input.addEventListener('keydown', function (e) {
        if (e.key === 'Enter' || e.key === ',') {
          e.preventDefault();
          addPill(input.value);
          input.value = '';
        } else if (e.key === 'Backspace' && !input.value) {
          var pills = container.querySelectorAll('.tag-pill');
          if (pills.length) {
            pills[pills.length - 1].remove();
            syncHidden();
          }
        }
      });
      input.addEventListener('blur', function () {
        if (input.value.trim()) {
          addPill(input.value);
          input.value = '';
        }
      });
      container.addEventListener('click', function (e) {
        if (e.target === container) input.focus();
      });
    }

    // Turning e-mail confirmation off confirms every account at once and
    // can't be undone: ask first.
    var confirmationToggle = document.getElementById('email_confirmation_enabled');
    document.getElementById('settings-form').addEventListener('submit', function (e) {
      if (confirmationToggle.defaultChecked && !confirmationToggle.checked
          && !confirm('Turn e-mail confirmation off? Every unconfirmed account becomes confirmed now, for good.')) {
        e.preventDefault();
      }
    });

    bindTagInput('exempt_ips');
    bindTagInput('turnstile_dev_hostnames');
  </script>"""


def _tag_pills(values: list[str]) -> str:
    return "".join(
        f'<span class="tag-pill" data-value="{html.escape(v)}">{html.escape(v)}'
        f'<button type="button" class="tag-remove" aria-label="Remove {html.escape(v)}">&times;</button></span>'
        for v in values
    )


def _settings_topbar() -> str:
    return f"""
  <header class="topbar">
    <a class="topbar-brand-link" href="{_P}">
      <div class="logo">&#x2699;</div>
      <div class="brand">
        <span class="brand-name">Site Settings</span>
        <span class="brand-sub">renar</span>
      </div>
    </a>
    <div class="topbar-fill"></div>
    <a class="admin-pill" href="{_P}">Admin</a>
    {_logout_button()}
  </header>"""


def _status_row(ss: SiteSettings) -> str:
    reg_dot = "var(--green)" if ss.registration_open else "var(--red)"
    invite_dot = "var(--accent)" if ss.invite_only else "var(--off)"
    turnstile_dot = "var(--green)" if ss.turnstile_enabled else "var(--off)"
    email_confirm_dot = "var(--green)" if ss.email_confirmation_enabled else "var(--off)"
    return f"""
    <div class="status-row">
      <div class="status-chip">
        <span class="status-dot" style="background:{reg_dot}"></span>
        <span class="status-chip-label">Registration</span>
        <span class="status-chip-value">{"Open" if ss.registration_open else "Closed"}</span>
      </div>
      <div class="status-chip">
        <span class="status-dot" style="background:{invite_dot}"></span>
        <span class="status-chip-label">Invite only</span>
        <span class="status-chip-value">{"On" if ss.invite_only else "Off"}</span>
      </div>
      <div class="status-chip">
        <span class="status-dot" style="background:{turnstile_dot}"></span>
        <span class="status-chip-label">Turnstile captcha</span>
        <span class="status-chip-value">{"On" if ss.turnstile_enabled else "Off"}</span>
      </div>
      <div class="status-chip">
        <span class="status-dot" style="background:{email_confirm_dot}"></span>
        <span class="status-chip-label">Email confirmation</span>
        <span class="status-chip-value">{"On" if ss.email_confirmation_enabled else "Off"}</span>
      </div>
    </div>"""


def _registration_toggles(ss: SiteSettings) -> str:
    return "".join([
        _toggle(
            ss,
            "registration_open",
            "Registration open",
            desc="New accounts can be created at all. Off closes signups completely.",
        ),
        _toggle(
            ss,
            "invite_only",
            "Invite only",
            desc="Require a valid invite code to register (see the Invite Codes page).",
        ),
        _toggle(
            ss,
            "turnstile_enabled",
            "Turnstile captcha",
            desc="Require a passed Cloudflare Turnstile check to register. Off falls back to IP rate-limiting only.",
        ),
        _toggle(
            ss,
            "email_confirmation_enabled",
            "Email confirmation",
            desc="Require a confirmation code before an account counts toward /stats/ranking, and before login "
            "past the grace period. Turning this off immediately confirms every currently-unconfirmed account.",
        ),
    ])


def _turnstile_warning() -> str:
    if settings.prod_turnstile_site_key and settings.prod_turnstile_secret_key:
        return ""
    return (
        '<p class="settings-warning">&#x26A0; PROD_TURNSTILE_SITE_KEY / PROD_TURNSTILE_SECRET_KEY '
        "are not set in this server's .env &mdash; turning this on has no effect until "
        "both are configured and the server is restarted.</p>"
    )


def _turnstile_hostnames(ss: SiteSettings) -> str:
    pills = _tag_pills(ss.turnstile_dev_hostnames)
    return f"""
        <div class="settings-grid" style="margin-top:.9rem">
          <div class="settings-field" style="grid-column: 1 / -1">
            <label for="turnstile_dev_hostnames_input">Turnstile dev hostnames</label>
            <div class="tag-input" id="turnstile_dev_hostnames_tags">
              {pills}
              <input type="text" id="turnstile_dev_hostnames_input" placeholder="Add a hostname, press Enter">
            </div>
            <input
              type="hidden"
              id="turnstile_dev_hostnames"
              name="turnstile_dev_hostnames"
              value="{html.escape(", ".join(ss.turnstile_dev_hostnames))}"
            >
          </div>
        </div>
        <p class="settings-hint">
          A request from this machine whose Host header exactly matches one of these gets DEV_TURNSTILE_SITE_KEY/
          DEV_TURNSTILE_SECRET_KEY instead of the PROD_TURNSTILE_* pair &mdash; e.g. <code>api.dev.renar.app</code>.
          Empty means every request gets the prod pair.
        </p>"""


def _brevo_key_warning() -> str:
    """The one warning, shown where e-mail settings are, while no Brevo key is set."""
    if settings.brevo_api_key:
        return ""
    return (
        '<p class="settings-warning">&#x26A0; BREVO_API_KEY is not set in this server\'s .env &mdash; '
        "no e-mail is sent (confirmation codes included; the log only says so, never the code). "
        "Set it in .env and restart to send real e-mails.</p>"
    )


def _registration_section(ss: SiteSettings) -> str:
    return f"""
      <div class="settings-section">
        <div class="settings-title"><span class="icon">&#x1F6AA;</span>Registration</div>
        {_registration_toggles(ss)}
        <p class="settings-hint">
          When <em>invite only</em> is on, <em>registration open</em> must also be on &mdash;
          otherwise registration is closed entirely regardless of invite codes.
        </p>
        {_turnstile_warning()}
        {_turnstile_hostnames(ss)}
        {_brevo_key_warning()}
      </div>"""


def _rate_limit_section(ss: SiteSettings) -> str:
    return f"""
      <div class="settings-section">
        <div class="settings-title"><span class="icon">&#x1F30A;</span>Rate limits &amp; flood protection</div>
        <div class="settings-grid">
          {_number_field(ss, "rate_limit_per_minute", "General req / IP / min (soft throttle)")}
          {_number_field(ss, "flood_ban_per_minute", "Flood ban threshold / IP / min")}
          {_number_field(ss, "auth_rate_limit_per_minute", "Auth req / IP / min (login + register)")}
          {_number_field(ss, "register_per_hour_per_ip", "New accounts / IP / hour")}
          {_number_field(ss, "username_check_per_minute", "Username checks / IP / min (signup, as typed)")}
        </div>
        <p class="settings-hint">
          The flood ban must be above the soft throttle, or it would ban whoever the throttle should only slow down.
        </p>
      </div>"""


def _login_backoff_section(ss: SiteSettings) -> str:
    return f"""
      <div class="settings-section">
        <div class="settings-title"><span class="icon">&#x23F3;</span>Login backoff</div>
        <div class="settings-grid">
          {_number_field(ss, "login_backoff_threshold", "Failures per (account, IP) before backoff")}
          {_number_field(ss, "login_backoff_account_threshold", "Failures per account (all IPs) before backoff")}
          {_number_field(ss, "login_backoff_minutes", "Backoff duration (minutes)")}
        </div>
      </div>"""


def _probe_section(ss: SiteSettings) -> str:
    return f"""
      <div class="settings-section">
        <div class="settings-title"><span class="icon">&#x1F50D;</span>Probe detection &amp; temp bans</div>
        <div class="settings-grid">
          {_number_field(ss, "probe_ban_threshold", "Unknown paths before temp ban")}
          {_number_field(ss, "probe_window_minutes", "Probe detection window (minutes)")}
          {_number_field(ss, "ban_minutes", "First-offense ban duration (minutes)")}
          {_number_field(ss, "strike_ban_threshold", "Offenses before permanent ban")}
        </div>
      </div>"""


def _network_section(ss: SiteSettings) -> str:
    exempt_pills = _tag_pills(ss.exempt_ips)
    return f"""
      <div class="settings-section">
        <div class="settings-title"><span class="icon">&#x1F310;</span>Network &amp; exemptions</div>
        {
        _toggle(
            ss,
            "trust_proxy_headers",
            "Trust X-Forwarded-For",
            desc="Only turn this on when there's an actual reverse proxy/CDN in front of this server.",
        )
    }
        <p class="settings-warning">
          &#x26A0; Without a real proxy, that header is entirely client-supplied:
          turning this on lets anyone spoof their IP to dodge every limit above,
          or get an innocent IP (the proxy's own) banned. Behind a proxy, turning
          this off makes every visitor count as the proxy's one IP: everybody shares
          the limits above, and one visitor's ban locks out all of them, you included.
        </p>
        <div class="settings-grid" style="margin-top:.9rem">
          <div class="settings-field" style="grid-column: 1 / -1">
            <label for="exempt_ips_input">Exempt IPs</label>
            <div class="tag-input" id="exempt_ips_tags">
              {exempt_pills}
              <input type="text" id="exempt_ips_input" placeholder="Add an IP, press Enter">
            </div>
            <input type="hidden" id="exempt_ips" name="exempt_ips" value="{html.escape(", ".join(ss.exempt_ips))}">
          </div>
        </div>
        <p class="settings-hint">
          These IPs skip rate limiting, probing detection, and bans entirely &mdash;
          reserve this for monitoring or local tooling, never a shared/public IP.
        </p>
      </div>"""


def _tmdb_section(ss: SiteSettings) -> str:
    return f"""
      <div class="settings-section">
        <div class="settings-title"><span class="icon">&#x1F3AC;</span>TMDB cache</div>
        <div class="settings-grid">
          {_number_field(ss, "tmdb_db_cache_hours", "Cache freshness (hours)")}
        </div>
        <p class="settings-hint">
          How long a persisted TMDB payload (details/season/credits of a tracked
          title) is served without re-contacting TMDB. Older copies refresh on
          access and are served stale only while TMDB is unreachable.
        </p>
      </div>"""


def _email_section(ss: SiteSettings) -> str:
    return f"""
      <div class="settings-section">
        <div class="settings-title"><span class="icon">&#x2709;</span>Email</div>
        <div class="settings-grid">
          <div class="settings-field">
            <label for="email_sender_name">Sender name</label>
            <input type="text" id="email_sender_name" name="email_sender_name"
                   value="{html.escape(ss.email_sender_name)}" maxlength="{SENDER_NAME_MAX}" required>
          </div>
          <div class="settings-field">
            <label for="email_sender_address">Sender address</label>
            <input type="email" id="email_sender_address" name="email_sender_address"
                   value="{html.escape(ss.email_sender_address)}" maxlength="{SENDER_ADDRESS_MAX}" required>
          </div>
          {_number_field(ss, "confirmation_code_ttl_minutes", "Confirmation code lifetime (minutes)")}
          {_number_field(ss, "email_confirmation_grace_days", "Login grace period (days)")}
          {_number_field(ss, "unconfirmed_account_cleanup_days", "Unconfirmed account cleanup (days)")}
        </div>
        <p class="settings-hint">
          Grace period: how long an unconfirmed account can still log in before being blocked.
          Cleanup: how long an unconfirmed account is kept before being deleted entirely. Cleanup
          should stay longer than the grace period, or accounts get deleted before ever being blocked.
        </p>
        {_brevo_key_warning()}
        <p class="settings-hint">
          Sender address must be on a domain verified with Brevo, or delivery will fail.
        </p>
      </div>"""


def _accounts_section(ss: SiteSettings) -> str:
    return f"""
      <div class="settings-section">
        <div class="settings-title"><span class="icon">&#x1F464;</span>Accounts</div>
        <div class="settings-grid">
          {_number_field(ss, "username_cooldown_days", "Username cooldown (days)")}
          {_number_field(ss, "deletion_grace_days", "Deletion grace period (days)")}
        </div>
        <p class="settings-hint">
          Cooldown: how long a released username stays blocked from re-registration after its
          account is deleted. Grace period: how long a self-requested account deletion stays
          pending &mdash; logging back in during the window cancels it &mdash; before the
          account is permanently purged.
        </p>
      </div>"""


def _links_sections() -> str:
    return f"""
      <div class="settings-section">
        <div class="settings-title"><span class="icon">&#x23F1;</span>Periodic background tasks</div>
        <p class="settings-hint">
          Every background task has its own enable switch and poll interval on the
          <a href="{_P}/periodic-tasks">Periodic Tasks</a> page.
        </p>
      </div>

      <div class="settings-section">
        <div class="settings-title"><span class="icon">&#x2728;</span>Premium features</div>
        <p class="settings-hint">
          Every premium feature has its own on/off switch on the
          <a href="{_P}/premium">Premium Features</a> page.
        </p>
      </div>"""


def _render_site_settings(ss: SiteSettings, flash: str = "") -> str:
    """The settings page. `flash` is the banner shown above it (empty for none)."""
    return f"""<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>Site Settings &middot; renar</title>
  <link rel="icon" href="{_FAVICON}">
  <style>{_BASE_CSS}{_PAGE_CSS}{_SWITCH_CSS}{_SETTINGS_CSS}{ABOUT_CSS}{_RESPONSIVE_CSS}</style>
</head>
<body>

{_settings_topbar()}

  <div class="page">
    {flash}
{_status_row(ss)}

    <form method="post" action="{_P}/settings" id="settings-form">
      <input type="hidden" name="loaded" value="{site_settings_edit.fingerprint(ss)}">
{_registration_section(ss)}
{_rate_limit_section(ss)}
{_login_backoff_section(ss)}
{_probe_section(ss)}
{_network_section(ss)}
{_tmdb_section(ss)}
{_email_section(ss)}
{_accounts_section(ss)}
{_links_sections()}

      <button class="settings-save" type="submit">Save all settings</button>
    </form>
{about_card()}
  </div>

{_SETTINGS_SCRIPT}
</body>
</html>"""


@router.get("/settings", response_class=HTMLResponse, include_in_schema=False)
def admin_settings(
    saved: bool = Query(default=False),
    _: str = Depends(_require_admin),
    db: Session = Depends(get_db),
):
    return _render_site_settings(get_site_settings(db), _SAVED_FLASH if saved else "")


@router.post("/settings", include_in_schema=False)
def save_settings(
    form: Annotated[SettingsPageForm, Form()],
    admin_user: str = Depends(_require_admin),
    db: Session = Depends(get_db),
):
    try:
        saved = site_settings_edit.save(db, form, form.loaded)
    except ActionRefused as exc:
        db.rollback()  # lets go of the settings row, and reads it afresh
        page = _render_site_settings(get_site_settings(db), _refused_flash(exc))
        return HTMLResponse(page, status_code=exc.status)
    if saved.confirmed:
        _log.info("admin=%s disabled email confirmation: bulk-confirmed %d accounts", admin_user, saved.confirmed)
    log_changes(saved, admin_user)
    return RedirectResponse(f"{_P}/settings?saved=1", status_code=303)
