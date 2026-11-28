#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/07/17 00:00:00.000000
Revised: 2026/11/25 11:01:03.315682

Admin user-management: list, detail, library drill-down, and all user
action endpoints (ban/unban, premium, verify, edit, password, delete).
"""

import html
import logging
from dataclasses import dataclass
from datetime import UTC, date, datetime, time, timedelta

from fastapi import APIRouter, BackgroundTasks, Depends, Form, HTTPException, Query
from fastapi.responses import HTMLResponse, RedirectResponse
from sqlalchemy import func, select
from sqlalchemy.exc import IntegrityError
from sqlalchemy.orm import Session

from ...constants import USERNAME_NO_AT
from ...database import get_db
from ...models import (
    Comment,
    EndpointStat,
    EpisodeWatch,
    LibraryEntry,
    LoginEvent,
    MediaType,
    ModerationAction,
    RequestDay,
    ReviewWhitelist,
    Title,
    User,
    WatchEvent,
    WatchStatus,
    utcnow,
)
from ...moderation.decisions import Measure, record_and_notify
from ...schemas import BCRYPT_MAX_PASSWORD_BYTES
from ...users import accounts, credentials
from ...users.auth import hash_password
from ...users.auth import require_admin as _require_admin
from ._html import (
    _BASE_CSS,
    _CHART_DAYS,
    _CHART_TIP,
    _DETAIL_CSS,
    _EMAIL_RE,
    _FAVICON,
    _P,
    _PAGE_CSS,
    _RESPONSIVE_CSS,
    _daily_counts,
    _daily_from_map,
    _endpoint_item,
    _fmt_ts,
    _logout_button,
    _render_daily_chart,
    _render_endpoint_bars,
    _render_hbars,
    _stat_tile,
    _usage_page,
    avatar_letter,
    confirm_attr,
)
from ._moderation_form import NOT_MODERATION, measure_fields, optional_measure_fields, optional_reason
from ._table_js import TABLE_JS, refresh_button

router = APIRouter()
_log = logging.getLogger(__name__)

_USERS_PAGE_SIZE = 200

# The same bounds registration enforces (schemas.UserCreate.username).
USERNAME_MIN = 3
USERNAME_MAX = 50

# Sentinel for a permanent grant: is_premium checks premium_until > utcnow(),
# there's no separate boolean, so "forever" is just a date past any realistic
# lapse. datetime.max itself doesn't round-trip through every DB driver.
PREMIUM_FOREVER = datetime(9999, 1, 1, tzinfo=UTC)

# Inline copies of renar_frontend's badge_premium.svg / badge_verified.svg —
# the admin pages have no static-asset pipeline, so the markup is embedded
# directly rather than referencing the frontend package.
_PREMIUM_BADGE_SVG = (
    '<svg viewBox="0 -1.25 24 24" width="{size}" height="{size}" style="vertical-align:middle">'
    '<defs><linearGradient id="xg-premium-{uid}" x1="12" y1="1.5" x2="12" y2="20.5"'
    ' gradientUnits="userSpaceOnUse"><stop offset="0" stop-color="#FFD65C"/>'
    '<stop offset="0.55" stop-color="#FFB224"/><stop offset="1" stop-color="#E88A00"/></linearGradient></defs>'
    '<circle cx="2.7" cy="6" r="1.7" fill="url(#xg-premium-{uid})"/>'
    '<circle cx="12" cy="3.2" r="1.9" fill="url(#xg-premium-{uid})"/>'
    '<circle cx="21.3" cy="6" r="1.7" fill="url(#xg-premium-{uid})"/>'
    '<path fill="url(#xg-premium-{uid})" d="M2.7 8.1 L7.7 11.5 L12 5.6 L16.3 11.5 L21.3 8.1 L19.8 16.3 L4.2 16.3 Z"/>'
    '<rect x="4.2" y="17.5" width="15.6" height="2.7" rx="1.35" fill="url(#xg-premium-{uid})"/>'
    '<path fill="#FFF6DC" d="M12 9.4 L14.1 12 L12 14.6 L9.9 12 Z"/></svg>'
)
_VERIFIED_BADGE_SVG = (
    '<svg viewBox="0 0 24 24" width="{size}" height="{size}" style="vertical-align:middle">'
    '<defs><linearGradient id="xg-verified-{uid}" x1="12" y1="1.5" x2="12" y2="22.5"'
    ' gradientUnits="userSpaceOnUse"><stop offset="0" stop-color="#38B6FF"/>'
    '<stop offset="1" stop-color="#0072DB"/></linearGradient></defs>'
    '<path fill="url(#xg-verified-{uid})" d="M23 12l-2.44-2.79.34-3.69-3.61-.82-1.89-3.2L12 2.96 8.6 1.5 6.71 4.69'
    'l-3.61.81.34 3.7L1 12l2.44 2.79-.34 3.7 3.61.82 1.89 3.2 3.4-1.47 3.4 1.46 1.89-3.19 3.61-.82-.34-3.69L23 12z"/>'
    '<path fill="#fff" d="M10.09 16.72l-3.8-3.81 1.48-1.48 2.32 2.33 5.85-5.87 1.48 1.48-7.33 7.35z"/></svg>'
)


def _premium_pills(user: User, size: int = 16) -> str:
    """Stored premium/verified state (shown even while lapsed — the admin
    needs to see what is on the account, not what currently renders).
    Premium/verified render as their brand badge icon (matching the app),
    not a text pill — "verification requested" has no icon and stays text."""
    pills = ""
    if user.verified:
        svg = _VERIFIED_BADGE_SVG.format(size=size, uid=user.id)
        pills += f' <span style="margin-left:.4rem" title="verified">{svg}</span>'
    elif user.is_premium:
        svg = _PREMIUM_BADGE_SVG.format(size=size, uid=user.id)
        pills += f' <span style="margin-left:.4rem" title="premium">{svg}</span>'
    if user.verification_requested:
        pills += ' <span class="pill" style="margin-left:.4rem">verification requested</span>'
    return pills


def _email_class(user: User) -> str:
    """CSS class coloring the email by confirmation state — backs
    /stats/ranking's percentile filter (see routers/stats.py._compute_ranking),
    surfaced here so an admin can see at a glance why an account isn't
    showing up on the leaderboard."""
    return "email-confirmed" if user.email_confirmed else "email-unconfirmed"


def _email_title(user: User) -> str:
    """Tooltip for the email cell — distinguishes a real OTP round trip from
    User.email_confirmation_bypassed (see its docstring in models.py)."""
    if not user.email_confirmed:
        return "email not confirmed"
    if user.email_confirmation_bypassed:
        return "email confirmed (bypassed: OTP was off at signup or when disabled)"
    return "email confirmed"


def _render_premium_actions(user: User) -> str:
    """Grant/revoke premium time and approve/revoke the verified badge."""
    uid = user.id
    if user.is_premium and user.premium_until >= PREMIUM_FOREVER:
        premium_state = "Premium active forever"
    elif user.is_premium:
        premium_state = f"Premium active until {_fmt_ts(user.premium_until)}"
    elif user.premium_until:
        premium_state = f"Premium lapsed {_fmt_ts(user.premium_until)}"
    else:
        premium_state = "No premium"
    revoke = ""
    if user.premium_until:
        revoke = (
            f'<form method="post" action="{_P}/users/{uid}/premium/revoke" style="display:contents"'
            f" {confirm_attr(f'Revoke premium for [{user.username}]?')}>"
            f'<button class="btn-sm" type="submit">Revoke premium</button></form>'
        )
    if user.verified:
        verify_action = (
            f'<form method="post" action="{_P}/users/{uid}/unverify" style="display:contents"'
            f" {confirm_attr(f'Revoke verified badge for [{user.username}]?')}>"
            f'<button class="btn-sm" type="submit">Revoke verified</button></form>'
        )
    elif user.verification_requested:
        verify_action = (
            f'<form method="post" action="{_P}/users/{uid}/verify" style="display:contents"'
            f" {confirm_attr(f'Grant verified badge to [{user.username}]?')}>"
            f'<button class="btn-sm btn-good" type="submit">Approve verification</button></form>'
            f'<form method="post" action="{_P}/users/{uid}/verify/deny" style="display:contents">'
            f'<button class="btn-sm" type="submit">Deny request</button></form>'
        )
    else:
        verify_action = (
            f'<form method="post" action="{_P}/users/{uid}/verify" style="display:contents"'
            f" {confirm_attr(f'Grant verified badge to [{user.username}]?')}>"
            f'<button class="btn-sm btn-good" type="submit">Grant verified</button></form>'
        )
    return f"""
    <div class="actions-card">
      <div class="actions-title">Premium &amp; verification</div>
      <div class="action-row">
        <span class="action-label">Status</span>
        <span style="font-size:.82rem;color:var(--text-2)">{premium_state}</span>
        {revoke}
      </div>
      <form class="action-row" method="post" action="{_P}/users/{uid}/premium">
        <label for="grant-days">Grant days</label>
        <input class="action-input" type="number" name="days" id="grant-days" min="1" placeholder="e.g. 30" required>
        <button class="btn-save" type="submit">Grant</button>
      </form>
      <form class="action-row" method="post" action="{_P}/users/{uid}/premium">
        <label for="grant-until">Until date</label>
        <input class="action-input" type="date" name="until_date" id="grant-until" required>
        <button class="btn-save" type="submit">Set</button>
      </form>
      <form class="action-row" method="post" action="{_P}/users/{uid}/premium"
            {confirm_attr(f"Grant permanent premium to [{user.username}]?")}>
        <span class="action-label">Forever</span>
        <input type="hidden" name="forever" value="1">
        <button class="btn-save" type="submit">Grant forever</button>
      </form>
      <div class="action-sep"></div>
      <div class="action-row">
        <span class="action-label">Verified badge</span>
        {verify_action}
      </div>
    </div>"""


def _render_account_actions(user: User, is_reviewer: bool = False) -> str:
    """Inline admin controls: edit username/email, set a new password, ban/delete."""
    uid = user.id
    if is_reviewer:
        review_whitelist_action = (
            f'<form method="post" action="{_P}/users/{uid}/unwhitelist-review" style="display:contents">'
            f'{optional_measure_fields()}<button class="btn-sm" type="submit">Remove from reviewer whitelist</button>'
            "</form>"
        )
    else:
        review_whitelist_action = (
            f'<form method="post" action="{_P}/users/{uid}/whitelist-review" style="display:contents">'
            f'<button class="btn-sm btn-good" type="submit">Add to reviewer whitelist</button></form>'
        )
    if user.banned:
        ban_action = (
            f'<form method="post" action="{_P}/users/{uid}/unban" style="display:contents">'
            f'<button class="btn-sm" type="submit">Unban</button></form>'
        )
    else:
        message = f"Ban [{user.username}]? They will be signed out, unable to log back in, and e-mailed the reason."
        ban_action = (
            f'<form method="post" action="{_P}/users/{uid}/ban" style="display:contents" {confirm_attr(message)}>'
            f'{measure_fields()}<button class="btn-sm" type="submit">Ban</button></form>'
        )
    cancel_deletion_action = (
        f'<form method="post" action="{_P}/users/{uid}/cancel-deletion" style="display:contents">'
        f'<button class="btn-sm" type="submit">Cancel pending deletion</button></form>'
        if user.deletion_requested_at
        else ""
    )
    return f"""
    <div class="actions-card">
      <div class="actions-title">Account actions</div>
      <form class="action-row" method="post" action="{_P}/users/{uid}/edit">
        <label for="edit-username">Username</label>
        <input class="action-input" type="text" name="username" id="edit-username"
               value="{html.escape(user.username, quote=True)}"
               minlength="{USERNAME_MIN}" maxlength="{USERNAME_MAX}" required>
        {optional_measure_fields()}
        <button class="btn-save" type="submit">Save</button>
      </form>
      <form class="action-row" method="post" action="{_P}/users/{uid}/edit">
        <label for="edit-email">Email</label>
        <input class="action-input" type="email" name="email" id="edit-email"
               value="{html.escape(user.email, quote=True)}" maxlength="255" required>
        <button class="btn-save" type="submit">Save</button>
      </form>
      <form class="action-row" method="post" action="{_P}/users/{uid}/password"
            {confirm_attr(f"Set a new password for [{user.username}]?")}>
        <label for="edit-password">New password</label>
        <input class="action-input" type="password" name="new_password" id="edit-password"
               placeholder="at least 8 characters" minlength="8" maxlength="72" required>
        <button class="btn-save" type="submit">Set password</button>
      </form>
      <div class="action-sep"></div>
      <div class="action-danger">
        <form method="post" action="{_P}/users/{uid}/reset-login-limit" style="display:contents">
          <button class="btn-sm" type="submit">Reset sign-in rate limit</button>
        </form>
        <form method="post" action="{_P}/users/{uid}/reset-onboarding" style="display:contents">
          <button class="btn-sm" type="submit">Reset onboarding</button>
        </form>
        {ban_action}
        {cancel_deletion_action}
        {review_whitelist_action}
        <form method="post" action="{_P}/users/{uid}/delete" style="display:contents"
              {confirm_attr(f"Permanently delete [{user.username}] and all their data?")}>
          {optional_measure_fields()}
          <button class="btn-sm btn-purge" type="submit">Delete account</button>
        </form>
      </div>
    </div>"""


@dataclass(frozen=True)
class _UserActivity:
    """The numbers on a user's page: all-time totals, and the timestamps
    behind the daily charts (last _CHART_DAYS only)."""

    logins: int
    last_login: datetime | None
    library_items: int
    comments: int
    favorites: int
    episodes_watched: int
    requests: int
    login_ts: list[datetime]
    watch_ts: list[datetime]
    comment_ts: list[datetime]
    add_ts: list[datetime]
    request_series: list[tuple]
    by_type: list[tuple]
    by_status: list[tuple]
    is_reviewer: bool


def _render_user_detail(user: User, activity: _UserActivity) -> str:
    name_esc = html.escape(user.username)
    if user.avatar:
        avatar = f'<img class="detail-avatar" src="{html.escape(user.avatar)}" alt="">'
    else:
        avatar = f'<span class="detail-avatar-fallback">{avatar_letter(user.username)}</span>'
    banned_badge = '<span class="pill">banned</span>' if user.banned else ""
    if user.deletion_requested_at:
        banned_badge += (
            f'<span class="pill" title="requested {user.deletion_requested_at:%Y-%m-%d %H:%M}">pending deletion</span>'
        )
    if activity.is_reviewer:
        banned_badge += '<span class="pill">reviewer</span>'
    banned_badge += _premium_pills(user)
    email_title = _email_title(user)

    tiles = "".join([
        _stat_tile("Logins", activity.logins),
        _stat_tile("API requests", activity.requests),
        _stat_tile("Library items", activity.library_items),
        _stat_tile("Comments", activity.comments),
        _stat_tile("Favorites", activity.favorites),
        _stat_tile("Episodes watched", activity.episodes_watched),
    ])

    endpoints_href = f"{_P}/users/{user.id}/endpoints"
    requests_footer = f'<a class="ep-more" href="{endpoints_href}">View endpoint breakdown &rarr;</a>'
    charts = "".join([
        _render_daily_chart("Requests per day", activity.request_series, "requests", footer=requests_footer),
        _render_daily_chart("Connections per day", _daily_counts(activity.login_ts), "logins"),
        _render_daily_chart("Watches per day", _daily_counts(activity.watch_ts), "watches"),
        _render_daily_chart("Comments per day", _daily_counts(activity.comment_ts), "comments"),
        _render_daily_chart("Library adds per day", _daily_counts(activity.add_ts), "added"),
        _render_hbars("Library by type", activity.by_type, "items", cap=True),
        _render_hbars("Library by status", activity.by_status, "items", cap=True),
    ])
    cards = _render_account_actions(user, activity.is_reviewer) + _render_premium_actions(user)
    actions = f'<div class="actions-grid" id="actions">{cards}</div>'

    return f"""<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>{name_esc} &middot; renar</title>
  <link rel="icon" href="{_FAVICON}">
  <style>{_BASE_CSS}{_PAGE_CSS}{_DETAIL_CSS}{_RESPONSIVE_CSS}</style>
</head>
<body>

  <header class="topbar">
    <a class="topbar-brand-link" href="{_P}">
      <div class="logo">&#x1F464;</div>
      <div class="brand">
        <span class="brand-name">User Detail</span>
        <span class="brand-sub">renar</span>
      </div>
    </a>
    <div class="topbar-fill"></div>
    <a class="admin-pill" href="{_P}/users">Users</a>
    {_logout_button()}
  </header>

  <div class="page">
    <a class="back-link" href="{_P}/users">&#8592; Back to users</a>

    <div class="detail-head">
      {avatar}
      <div class="detail-id">
        <div class="detail-name">{name_esc}{banned_badge}</div>
        <div class="detail-email">
          <span class="{_email_class(user)}" title="{email_title}">{html.escape(user.email)}</span>
        </div>
        <div class="detail-meta">
          <div>Joined {_fmt_ts(user.created_at)}</div>
          <div>Last login {_fmt_ts(activity.last_login)}</div>
          <div>Last active {_fmt_ts(user.last_active_at)}</div>
        </div>
      </div>
    </div>

    {actions}

    <div class="stats">{tiles}</div>

    <div class="charts-grid">{charts}</div>
  </div>
  {_CHART_TIP}
</body>
</html>"""


def _account_link(user_id: int, label: str, css: str) -> str:
    """A link to the user page's account actions: ban and delete need a
    reason picked there, so the list never does them itself."""
    return f'<a class="btn-sm {css}" href="{_P}/users/{user_id}#actions">{label}</a>'


def _ts_cell(ts: datetime | None) -> str:
    return f'<td class="td-ts" data-sort="{ts.isoformat() if ts else ""}">{_fmt_ts(ts)}</td>'


def _render_users(
    users: list[User],
    item_counts: dict[int, int],
    comment_counts: dict[int, int],
    login_counts: dict[int, int],
    last_logins: dict,
    request_counts: dict[int, int],
    totals: dict[str, int],
    page: int = 1,
    total_pages: int = 1,
) -> str:
    rows = ""
    for u in sorted(users, key=lambda u: u.username.lower()):
        name_esc = html.escape(u.username)
        if u.avatar:
            avatar = f'<img class="avatar" src="{html.escape(u.avatar)}" alt="">'
        else:
            avatar = f'<span class="avatar-fallback">{avatar_letter(u.username)}</span>'
        name_link = f'<a class="td-link" href="{_P}/users/{u.id}">{name_esc}</a>'
        badge = ""
        if u.banned:
            ban_action = f"""<form method="post" action="{_P}/users/{u.id}/unban" style="display:contents">
              <button class="btn-sm" type="submit">Unban</button>
            </form>"""
            badge = ' <span class="pill" style="margin-left:.4rem">banned</span>'
        else:
            ban_action = _account_link(u.id, "Ban&hellip;", "btn-warn")
        badge += _premium_pills(u)
        email_title = _email_title(u)
        n_comments = comment_counts.get(u.id, 0)
        comments_cell = str(n_comments)
        if n_comments:
            comments_cell = f'<a class="td-link" href="{_P}/comments?user_id={u.id}">{n_comments}</a>'
        rows += f"""
        <tr>
          <td class="td-label"><div class="user-cell">{avatar}<span>{name_link}{badge}</span></div></td>
          <td class="td-email"><span class="{_email_class(u)}" title="{email_title}">{html.escape(u.email)}</span></td>
          <td class="td-count">{item_counts.get(u.id, 0)}</td>
          <td class="td-count">{comments_cell}</td>
          <td class="td-count">{login_counts.get(u.id, 0)}</td>
          <td class="td-count">{request_counts.get(u.id, 0)}</td>
          {_ts_cell(u.created_at)}
          {_ts_cell(last_logins.get(u.id))}
          {_ts_cell(u.last_active_at)}
          <td><div class="td-actions">
            {ban_action}
            {_account_link(u.id, "Delete&hellip;", "btn-purge")}
          </div></td>
        </tr>"""

    empty_row = '<tr><td colspan="10" class="empty">No users</td></tr>' if not rows else ""

    return f"""<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>User Manager &middot; renar</title>
  <link rel="icon" href="{_FAVICON}">
  <style>{_BASE_CSS}{_PAGE_CSS}{_RESPONSIVE_CSS}</style>
</head>
<body>

  <header class="topbar">
    <a class="topbar-brand-link" href="{_P}">
      <div class="logo">&#x1F465;</div>
      <div class="brand">
        <span class="brand-name">User Manager</span>
        <span class="brand-sub">renar</span>
      </div>
    </a>
    <div class="topbar-fill"></div>
    <a class="admin-pill" href="{_P}">Admin</a>
    {_logout_button()}
  </header>

  <div class="page">

    <div class="stats">
      <div class="stat">
        <div class="stat-label">Users</div>
        <div class="stat-value" id="stat-users">{totals["users"]}</div>
      </div>
      <div class="stat">
        <div class="stat-label">Media Items</div>
        <div class="stat-value" id="stat-items">{totals["items"]}</div>
      </div>
      <div class="stat">
        <div class="stat-label">Episode Watches</div>
        <div class="stat-value" id="stat-watches">{totals["watches"]}</div>
      </div>
      <div class="stat">
        <div class="stat-label">Comments</div>
        <div class="stat-value" id="stat-comments">{totals["comments"]}</div>
      </div>
      <div class="stat">
        <div class="stat-label">Active Today</div>
        <div class="stat-value" id="stat-active-today">{totals["active_today"]}</div>
      </div>
      <div class="stat">
        <div class="stat-label">Active (7d)</div>
        <div class="stat-value" id="stat-active-7d">{totals["active_7d"]}</div>
      </div>
      <div class="stat">
        <div class="stat-label">Hero on</div>
        <div class="stat-value" id="stat-home-hero">{totals["home_hero_on"]}</div>
      </div>
      <div class="stat">
        <div class="stat-label">Opens on Home</div>
        <div class="stat-value" id="stat-home-launch">{totals["home_on_launch_on"]}</div>
      </div>
      <div class="stat">
        <div class="stat-label">Bypassed Confirmation</div>
        <div class="stat-value" id="stat-bypassed-confirmation">{totals["bypassed_confirmation"]}</div>
      </div>
    </div>

    <div class="card">
      <div class="card-header">
        {refresh_button("Refresh users")}
        <h2 class="card-title">Users</h2>
        <span class="pill" id="pill-users">{totals["users"]} registered</span>
      </div>
      <div style="overflow-x:auto">
      <table id="users-table">
        <thead>
          <tr>
            <th data-col="0" data-type="text">User</th>
            <th data-col="1" data-type="text">Email</th>
            <th data-col="2" data-type="num">Items</th>
            <th data-col="3" data-type="num">Comments</th>
            <th data-col="4" data-type="num">Logins</th>
            <th data-col="5" data-type="num">Requests</th>
            <th data-col="6" data-type="text">Joined</th>
            <th data-col="7" data-type="text">Last login</th>
            <th data-col="8" data-type="text">Last active</th>
            <th></th>
          </tr>
        </thead>
        <tbody id="users-tbody">
          {rows}{empty_row}
        </tbody>
      </table>
      </div>
    </div>

  </div>

  <script>
{TABLE_JS}
    var resortUsers = bindSort(document.getElementById('users-table'));
    function refreshTable() {{
      var stats = Array.from(document.querySelectorAll('.stat-value[id]'), function (el) {{ return el.id; }});
      return refreshParts(stats.concat('users-tbody', 'pill-users'), resortUsers);
    }}
  </script>
  {_pagination_nav(page, total_pages)}
</body>
</html>"""


def _pagination_nav(page: int, total_pages: int) -> str:
    """Simple prev/next page controls; only rendered when there is more than one page."""
    if total_pages <= 1:
        return ""
    prev_link = (
        f'<a class="admin-pill" href="{_P}/users?page={page - 1}">&laquo; Prev</a>'
        if page > 1
        else '<span class="admin-pill" style="opacity:.4">&laquo; Prev</span>'
    )
    next_link = (
        f'<a class="admin-pill" href="{_P}/users?page={page + 1}">Next &raquo;</a>'
        if page < total_pages
        else '<span class="admin-pill" style="opacity:.4">Next &raquo;</span>'
    )
    return (
        f'<div style="display:flex;gap:.5rem;justify-content:center;padding:1rem 0">'
        f"{prev_link} <span>Page {page} / {total_pages}</span> {next_link}</div>"
    )


def _render_user_library(user: User, entries: list[LibraryEntry], filter_label: str) -> str:
    rows = ""
    for e in entries:
        rating = e.rating if e.rating is not None else "&mdash;"
        rows += f"""
        <tr>
          <td class="td-label">{html.escape(e.title)}</td>
          <td class="td-count">{e.year or "&mdash;"}</td>
          <td><span class="type-pill">{html.escape(e.media_type.value.replace("_", " "))}</span></td>
          <td class="td-email">{html.escape(e.status.value.replace("_", " "))}</td>
          <td class="td-count">{rating}</td>
        </tr>"""
    empty_row = '<tr><td colspan="5" class="empty">No titles</td></tr>' if not rows else ""
    name_esc = html.escape(user.username)
    inner = f"""
    <div class="card">
      <div class="card-header">
        <h2 class="card-title">{name_esc} &middot; {html.escape(filter_label)}</h2>
        <span class="pill">{len(entries)} titles</span>
      </div>
      <div style="overflow-x:auto">
      <table>
        <thead>
          <tr><th>Title</th><th>Year</th><th>Type</th><th>Status</th><th>Rating</th></tr>
        </thead>
        <tbody>{rows}{empty_row}</tbody>
      </table>
      </div>
    </div>"""
    return _usage_page(f"{user.username} · library", "&#x1F4DA;", f"{_P}/users/{user.id}", "Back to user", inner)


# ---------------------------------------------------------------------------
# Routes
# ---------------------------------------------------------------------------


@router.get("/users", response_class=HTMLResponse, include_in_schema=False)
def list_users(
    page: int = Query(default=1, ge=1),
    _: str = Depends(_require_admin),
    db: Session = Depends(get_db),
):
    total_users = db.query(func.count(User.id)).scalar() or 0
    offset = (page - 1) * _USERS_PAGE_SIZE
    users = db.query(User).order_by(User.username).offset(offset).limit(_USERS_PAGE_SIZE).all()
    # Aggregate lookups scoped to the current page only — avoids full-table
    # GROUP BY scans on every render when the user base is large.
    page_user_ids = [u.id for u in users]
    item_counts = (
        dict(
            db.query(LibraryEntry.user_id, func.count())
            .filter(LibraryEntry.user_id.in_(page_user_ids))
            .group_by(LibraryEntry.user_id)
            .all()
        )
        if page_user_ids
        else {}
    )
    comment_counts = (
        dict(
            db.query(Comment.user_id, func.count())
            .filter(Comment.user_id.in_(page_user_ids))
            .group_by(Comment.user_id)
            .all()
        )
        if page_user_ids
        else {}
    )
    login_counts = (
        dict(
            db.query(LoginEvent.user_id, func.count())
            .filter(LoginEvent.user_id.in_(page_user_ids))
            .group_by(LoginEvent.user_id)
            .all()
        )
        if page_user_ids
        else {}
    )
    last_logins = (
        dict(
            db.query(LoginEvent.user_id, func.max(LoginEvent.created_at))
            .filter(LoginEvent.user_id.in_(page_user_ids))
            .group_by(LoginEvent.user_id)
            .all()
        )
        if page_user_ids
        else {}
    )
    request_counts = (
        {
            uid: int(total)
            for uid, total in db.query(RequestDay.user_id, func.sum(RequestDay.count))
            .filter(RequestDay.user_id.in_(page_user_ids))
            .group_by(RequestDay.user_id)
            .all()
        }
        if page_user_ids
        else {}
    )
    now = utcnow()
    totals = {
        "users": total_users,
        "items": db.query(func.count(LibraryEntry.id)).scalar() or 0,
        "watches": db.query(func.count(EpisodeWatch.id)).scalar() or 0,
        "comments": db.query(func.count(Comment.id)).scalar() or 0,
        "active_today": db.query(func.count(User.id)).filter(User.last_active_at >= now - timedelta(days=1)).scalar()
        or 0,
        "active_7d": db.query(func.count(User.id)).filter(User.last_active_at >= now - timedelta(days=7)).scalar() or 0,
        "home_hero_on": db.query(func.count(User.id)).filter(User.home_hero_enabled.is_(True)).scalar() or 0,
        "home_on_launch_on": db.query(func.count(User.id)).filter(User.home_on_launch.is_(True)).scalar() or 0,
        # Answers TODO.md's open question: no aggregate visibility
        # existed into how many accounts never proved email ownership
        # (bypassed via the email_confirmation_enabled toggle being off at
        # registration time) vs. genuinely confirmed via a real OTP round trip.
        "bypassed_confirmation": db.query(func.count(User.id))
        .filter(User.email_confirmation_bypassed.is_(True))
        .scalar()
        or 0,
    }
    total_pages = max(1, -(-total_users // _USERS_PAGE_SIZE))  # ceiling division
    return _render_users(
        users,
        item_counts,
        comment_counts,
        login_counts,
        last_logins,
        request_counts,
        totals,
        page=page,
        total_pages=total_pages,
    )


def _count(db: Session, column, *filters) -> int:
    return db.query(func.count(column)).filter(*filters).scalar() or 0


def _chart_timestamps(db: Session, column, *filters) -> list[datetime]:
    """The column's values inside the daily charts' window."""
    since = utcnow() - timedelta(days=_CHART_DAYS)
    return [ts for (ts,) in db.query(column).filter(column >= since, *filters)]


def _user_activity(db: Session, user_id: int) -> _UserActivity:
    logins = LoginEvent.user_id == user_id
    comments = Comment.user_id == user_id
    entries = LibraryEntry.user_id == user_id
    own_entries = select(LibraryEntry.id).where(entries)
    return _UserActivity(
        logins=_count(db, LoginEvent.id, logins),
        last_login=db.query(func.max(LoginEvent.created_at)).filter(logins).scalar(),
        library_items=_count(db, LibraryEntry.id, entries),
        comments=_count(db, Comment.id, comments),
        favorites=_count(db, LibraryEntry.id, entries, LibraryEntry.is_favorite.is_(True)),
        episodes_watched=_count(db, EpisodeWatch.id, EpisodeWatch.media_item_id.in_(own_entries)),
        requests=int(db.query(func.sum(RequestDay.count)).filter(RequestDay.user_id == user_id).scalar() or 0),
        login_ts=_chart_timestamps(db, LoginEvent.created_at, logins),
        watch_ts=_chart_timestamps(db, WatchEvent.watched_at, WatchEvent.media_item_id.in_(own_entries)),
        comment_ts=_chart_timestamps(db, Comment.created_at, comments),
        add_ts=_chart_timestamps(db, LibraryEntry.created_at, entries),
        request_series=_request_series(db, user_id),
        by_type=_library_by_type(db, user_id),
        by_status=_library_by_status(db, user_id),
        is_reviewer=db.query(ReviewWhitelist).filter(ReviewWhitelist.user_id == user_id).first() is not None,
    )


def _request_series(db: Session, user_id: int) -> list[tuple]:
    since = utcnow().date() - timedelta(days=_CHART_DAYS - 1)
    rows = db.query(RequestDay.day, RequestDay.count).filter(RequestDay.user_id == user_id, RequestDay.day >= since)
    return _daily_from_map(dict(rows.all()))


# Both breakdowns: fixed order, only rows with data, labels humanized
# (tv_show -> "tv show"), each linking to the titles in that bucket.


def _library_by_type(db: Session, user_id: int) -> list[tuple]:
    counts = dict(
        db.query(Title.media_type, func.count())
        .join(LibraryEntry, LibraryEntry.title_id == Title.id)
        .filter(LibraryEntry.user_id == user_id)
        .group_by(Title.media_type)
        .all()
    )
    href = f"{_P}/users/{user_id}/library?media_type="
    return [(m.value.replace("_", " "), counts[m], f"{href}{m.value}") for m in MediaType if counts.get(m)]


def _library_by_status(db: Session, user_id: int) -> list[tuple]:
    counts = dict(
        db.query(LibraryEntry.status, func.count())
        .filter(LibraryEntry.user_id == user_id)
        .group_by(LibraryEntry.status)
        .all()
    )
    href = f"{_P}/users/{user_id}/library?status="
    return [(st.value.replace("_", " "), counts[st], f"{href}{st.value}") for st in WatchStatus if counts.get(st)]


@router.get("/users/{user_id}", response_class=HTMLResponse, include_in_schema=False)
def user_detail(
    user_id: int,
    _: str = Depends(_require_admin),
    db: Session = Depends(get_db),
):
    user = db.get(User, user_id)
    if not user:
        raise HTTPException(status_code=404, detail="User not found")

    return _render_user_detail(user, _user_activity(db, user_id))


@router.get("/users/{user_id}/endpoints", response_class=HTMLResponse, include_in_schema=False)
def user_endpoints(
    user_id: int,
    _: str = Depends(_require_admin),
    db: Session = Depends(get_db),
):
    user = db.get(User, user_id)
    if not user:
        raise HTTPException(status_code=404, detail="User not found")
    rows = (
        db.query(EndpointStat.method, EndpointStat.path, func.sum(EndpointStat.count))
        .filter(EndpointStat.user_id == user_id)
        .group_by(EndpointStat.method, EndpointStat.path)
        .all()
    )
    rows = sorted(rows, key=lambda r: r[2] or 0, reverse=True)
    items = [_endpoint_item(m, p, t) for m, p, t in rows]
    inner = (
        f'<div class="detail-head"><div class="detail-id">'
        f'<div class="detail-name">{html.escape(user.username)}</div>'
        f'<div class="detail-meta">Full requests-by-endpoint breakdown</div>'
        f"</div></div>{_render_endpoint_bars(items, title='Requests by endpoint')}"
    )
    return _usage_page(f"{user.username} · endpoints", "&#x1F517;", f"{_P}/users/{user_id}", "Back to user", inner)


@router.get("/users/{user_id}/library", response_class=HTMLResponse, include_in_schema=False)
def user_library(
    user_id: int,
    media_type: MediaType | None = Query(default=None),
    status: WatchStatus | None = Query(default=None),
    _: str = Depends(_require_admin),
    db: Session = Depends(get_db),
):
    user = db.get(User, user_id)
    if not user:
        raise HTTPException(status_code=404, detail="User not found")
    query = (
        db.query(LibraryEntry).join(Title, LibraryEntry.title_id == Title.id).filter(LibraryEntry.user_id == user_id)
    )
    if media_type is not None:
        query = query.filter(Title.media_type == media_type)
        label = media_type.value.replace("_", " ")
    elif status is not None:
        query = query.filter(LibraryEntry.status == status)
        label = status.value.replace("_", " ")
    else:
        label = "all titles"
    entries = query.order_by(Title.title).all()
    return _render_user_library(user, entries, label)


@router.post("/users/{user_id}/premium", include_in_schema=False)
def grant_premium(
    user_id: int,
    days: int | None = Form(None, ge=1),
    until_date: date | None = Form(None),
    forever: bool = Form(False),
    admin_user: str = Depends(_require_admin),
    db: Session = Depends(get_db),
):
    user = db.get(User, user_id)
    if not user:
        raise HTTPException(status_code=404, detail="User not found")

    if forever:
        user.premium_until = PREMIUM_FOREVER
    elif until_date is not None:
        new_until = datetime.combine(until_date, time.min, tzinfo=UTC)
        if new_until <= utcnow():
            raise HTTPException(status_code=422, detail="until_date must be in the future")
        user.premium_until = new_until
    elif days is not None:
        # No `days < 1` check in the body: the `ge=1` bound on the parameter
        # itself rejects that before the handler runs. There is deliberately
        # no *upper* bound — see test_premium.py's
        # test_admin_grant_premium_large_days_allowed: the old 3650-day cap
        # was an arbitrary sanity limit, not a real constraint.
        # extend from whichever is later: an active subscription keeps its
        # remaining time, a lapsed one restarts from now
        base = user.premium_until if user.is_premium else utcnow()
        # Clamp instead of overflowing. Two ways this used to 500, both
        # fuzz-discovered and neither reachable by the DataError handler in
        # main.py (they're plain Python OverflowErrors, raised before any DB
        # write): `base` already at the PREMIUM_FOREVER sentinel (9999-01-01)
        # so adding even one day leaves datetime's range, and a `days` value
        # so large that `timedelta(days=days)` can't be constructed at all
        # (timedelta.max is ~10**9 days). Comparing the plain integers first
        # avoids building the timedelta in either case — `remaining_days` is
        # never more than ~2.9M, so any grant at or beyond it is a permanent
        # one, and topping up an already-permanent subscription just leaves
        # it permanent.
        remaining_days = (PREMIUM_FOREVER - base).days
        user.premium_until = base + timedelta(days=days) if days < remaining_days else max(base, PREMIUM_FOREVER)
    else:
        raise HTTPException(status_code=422, detail="one of days, until_date, forever is required")

    db.commit()
    _log.info(
        "admin=%s granted premium to user id=%s username=%s (until %s)",
        admin_user,
        user_id,
        user.username,
        user.premium_until.isoformat(),
    )
    return RedirectResponse(f"{_P}/users/{user_id}", status_code=303)


@router.post("/users/{user_id}/premium/revoke", include_in_schema=False)
def revoke_premium(
    user_id: int,
    admin_user: str = Depends(_require_admin),
    db: Session = Depends(get_db),
):
    user = db.get(User, user_id)
    if not user:
        raise HTTPException(status_code=404, detail="User not found")
    user.premium_until = None
    db.commit()
    _log.info("admin=%s revoked premium for user id=%s username=%s", admin_user, user_id, user.username)
    return RedirectResponse(f"{_P}/users/{user_id}", status_code=303)


@router.post("/users/{user_id}/cancel-deletion", include_in_schema=False)
def admin_cancel_deletion(
    user_id: int,
    admin_user: str = Depends(_require_admin),
    db: Session = Depends(get_db),
):
    user = db.get(User, user_id)
    if not user:
        raise HTTPException(status_code=404, detail="User not found")
    accounts.cancel_deletion(user, db)
    _log.info("admin=%s cancelled pending deletion for user id=%s username=%s", admin_user, user_id, user.username)
    return RedirectResponse(f"{_P}/users/{user_id}", status_code=303)


@router.post("/users/{user_id}/verify", include_in_schema=False)
def verify_user(
    user_id: int,
    admin_user: str = Depends(_require_admin),
    db: Session = Depends(get_db),
):
    user = db.get(User, user_id)
    if not user:
        raise HTTPException(status_code=404, detail="User not found")
    user.verified = True
    user.verification_requested = False
    db.commit()
    _log.info("admin=%s verified user id=%s username=%s", admin_user, user_id, user.username)
    return RedirectResponse(f"{_P}/users/{user_id}", status_code=303)


@router.post("/users/{user_id}/unverify", include_in_schema=False)
def unverify_user(
    user_id: int,
    admin_user: str = Depends(_require_admin),
    db: Session = Depends(get_db),
):
    user = db.get(User, user_id)
    if not user:
        raise HTTPException(status_code=404, detail="User not found")
    user.verified = False
    user.verification_requested = False
    db.commit()
    _log.info("admin=%s unverified user id=%s username=%s", admin_user, user_id, user.username)
    return RedirectResponse(f"{_P}/users/{user_id}", status_code=303)


@router.post("/users/{user_id}/verify/deny", include_in_schema=False)
def deny_verification(
    user_id: int,
    admin_user: str = Depends(_require_admin),
    db: Session = Depends(get_db),
):
    user = db.get(User, user_id)
    if not user:
        raise HTTPException(status_code=404, detail="User not found")
    user.verification_requested = False
    db.commit()
    _log.info("admin=%s denied verification request for user id=%s username=%s", admin_user, user_id, user.username)
    return RedirectResponse(f"{_P}/users/{user_id}", status_code=303)


# Both cleaners mirror the normalization registration applies (routers/auth.py),
# or the panel could create a case-variant duplicate (Foo@Example.com next to
# foo@example.com) that the unique index doesn't catch.


def _clean_username(db: Session, user: User, value: str | None) -> str | None:
    """The username to store, None when it doesn't change."""
    name = user.username if value is None else value.strip()
    if name == user.username:
        return None
    if not USERNAME_MIN <= len(name) <= USERNAME_MAX or "\x00" in name:
        raise HTTPException(status_code=422, detail=f"Username must be {USERNAME_MIN}-{USERNAME_MAX} characters")
    if "@" in name:
        raise HTTPException(status_code=422, detail=USERNAME_NO_AT)
    if db.query(User).filter(User.username == name).first():
        raise HTTPException(status_code=409, detail="Username already taken")
    return name


def _clean_email(db: Session, user: User, value: str | None) -> str | None:
    """The address to store, None when it doesn't change."""
    email = user.email if value is None else value.strip().lower()
    if email == user.email:
        return None
    if not _EMAIL_RE.match(email):
        raise HTTPException(status_code=422, detail="Invalid email address")
    if db.query(User).filter(User.email == email).first():
        raise HTTPException(status_code=409, detail="Email already taken")
    return email


def _username_measure(user: User, new_username: str, form: tuple[str, str, str]) -> Measure | None:
    """A username changed as a moderation measure gets a decision and a
    statement; "Not a moderation measure" (a typo fix) gets neither."""
    reason, details, admin_user = form
    action = ModerationAction.username_reset
    picked = optional_reason(action, reason)
    if picked is None:
        return None
    return Measure(
        action=action,
        reason=picked,
        moderator=admin_user,
        user=user,
        details=details,
        content=user.username,
        new_username=new_username,
        old_username=user.username,
    )


def _apply_edit(db: Session, user: User, new_username: str | None, new_email: str | None) -> None:
    """Write the edit without committing; 409 when another account took the
    name or the address since the check."""
    user.username = new_username or user.username
    user.email = new_email or user.email
    try:
        db.flush()
    except IntegrityError as exc:
        db.rollback()
        raise HTTPException(status_code=409, detail="Username or email already taken") from exc


@router.post("/users/{user_id}/edit", include_in_schema=False)
def edit_user(
    user_id: int,
    background_tasks: BackgroundTasks,
    username: str | None = Form(default=None),
    email: str | None = Form(default=None),
    reason: str = Form(default=NOT_MODERATION),
    details: str = Form(default=""),
    admin_user: str = Depends(_require_admin),
    db: Session = Depends(get_db),
):
    user = db.get(User, user_id)
    if not user:
        raise HTTPException(status_code=404, detail="User not found")
    new_username = _clean_username(db, user, username)
    new_email = _clean_email(db, user, email)
    measure = _username_measure(user, new_username, (reason, details, admin_user)) if new_username else None
    _apply_edit(db, user, new_username, new_email)
    if measure is not None:
        # Commits the rename and its decision together: neither exists alone.
        record_and_notify(db, measure, background_tasks)
    db.commit()
    _log.info("admin=%s edited user id=%s (username/email)", admin_user, user_id)
    return RedirectResponse(f"{_P}/users/{user_id}", status_code=303)


@router.post("/users/{user_id}/password", include_in_schema=False)
def set_user_password(
    user_id: int,
    new_password: str = Form(...),
    admin_user: str = Depends(_require_admin),
    db: Session = Depends(get_db),
):
    user = db.get(User, user_id)
    if not user:
        raise HTTPException(status_code=404, detail="User not found")
    # bcrypt refuses >BCRYPT_MAX_PASSWORD_BYTES; mirror the registration floor of 8.
    if len(new_password) < 8 or len(new_password.encode()) > BCRYPT_MAX_PASSWORD_BYTES:
        raise HTTPException(status_code=422, detail="Password must be 8-72 characters")
    user.password_hash = hash_password(new_password)
    user.password_changed_at = utcnow()
    db.commit()
    _log.info("admin=%s reset password for user id=%s username=%s", admin_user, user_id, user.username)
    return RedirectResponse(f"{_P}/users/{user_id}", status_code=303)


@router.post("/users/{user_id}/reset-login-limit", include_in_schema=False)
def reset_user_login_limit(
    user_id: int,
    admin_user: str = Depends(_require_admin),
    db: Session = Depends(get_db),
):
    user = db.get(User, user_id)
    if not user:
        raise HTTPException(status_code=404, detail="User not found")
    credentials.reset_backoff(user)
    _log.info("admin=%s reset login rate limit for user id=%s username=%s", admin_user, user_id, user.username)
    return RedirectResponse(f"{_P}/users/{user_id}", status_code=303)


@router.post("/users/{user_id}/reset-onboarding", include_in_schema=False)
def reset_user_onboarding(
    user_id: int,
    admin_user: str = Depends(_require_admin),
    db: Session = Depends(get_db),
):
    user = db.get(User, user_id)
    if not user:
        raise HTTPException(status_code=404, detail="User not found")
    user.has_seen_welcome = False
    db.commit()
    _log.info("admin=%s reset onboarding for user id=%s username=%s", admin_user, user_id, user.username)
    return RedirectResponse(f"{_P}/users/{user_id}", status_code=303)
