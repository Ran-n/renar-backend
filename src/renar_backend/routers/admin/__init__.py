#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/07/17 00:00:00.000000
Revised: 2026/12/14 04:33:16.379927

Admin router package.

Aggregates all domain-specific sub-routers into a single APIRouter that
main.py registers as ``app.include_router(admin.router)``.

Sub-module layout
-----------------
dashboard        — admin landing page (service tiles, quick links)
login            — sign-in page (username + password) and logout
enrol            — an admin account's authenticator set-up after its first sign-in
login_code       — the sign-in's second step: the authenticator or recovery code
security         — the signed-in admin's recovery codes
devices          — phones paired with the signed-in admin (pair, list, remove)
phone_auth       — the paired phone's JSON sign-in (pair, challenge, session)
users            — user list, detail view, library, and the user-action POSTs
account_moderation — ban/unban, review rights, account deletion (moderation decisions)
decisions        — the list of moderation decisions and their e-mail status
analytics        — site-wide usage stats and per-endpoint caller breakdown
moderation       — comment review/deletion and banned-IP management
reports          — reported reviews (with delete) and reported users
settings         — site settings read/write
invites          — invite-code generation and lifecycle management
periodic_tasks   — per-task enable/interval controls and run status
premium          — per-feature premium perk toggles
app_releases     — uploaded Android APKs for in-app updates (upload, list, delete)
update           — one-click server update (fast-forward, sync, migrate, reload)
_html            — shared CSS constants, chart helpers, HTML utilities
_theme           — the panel's dark and light palettes
_table_js        — the sortable, refreshable table script
_settings_form   — the site settings save's audit lines (bounds and checks: site_settings_edit.py)
_refusal         — a service's ActionRefused answered as the route's HTTP error
_moderation_form — the reason picker every moderation form shares
_roles           — what a moderator may open; _guard enforces it on every route
_panel_ui        — the cards, notices, buttons and code field the own-account pages share
_user_roles      — which accounts have a panel role, and the pill the Users pages show
_reauth          — an authenticator code confirming an action while already signed in (no abuse strike)
_about           — the About card at the bottom of the Site Settings page
legal_notices    — the legal-notice sender: how many accounts to tell, the preview, the send
"""

from fastapi import APIRouter, Depends
from fastapi.responses import HTMLResponse

from . import (
    account_moderation,
    analytics,
    app_releases,
    dashboard,
    decisions,
    devices,
    enrol,
    invites,
    legal_notices,
    login,
    login_code,
    moderation,
    periodic_tasks,
    phone_auth,
    premium,
    reports,
    security,
    update,
    users,
)
from . import settings as settings_panel
from ._guard import enforce_role
from ._html import _P

# Every route passes the role check first (moderators see only their part).
router = APIRouter(prefix=_P, tags=["admin"], dependencies=[Depends(enforce_role)])

# The admin root path — registered here (not in dashboard.py) because FastAPI
# rejects including a sub-router that has both an empty prefix AND an empty
# route path. The trailing-slash variant lives in dashboard.router ("/").
router.add_api_route(
    "",
    dashboard.admin_dashboard,
    methods=["GET"],
    response_class=HTMLResponse,
    include_in_schema=False,
)

router.include_router(login.router)
router.include_router(login_code.router)
router.include_router(enrol.router)
router.include_router(security.router)
router.include_router(devices.router)
router.include_router(phone_auth.router)
router.include_router(dashboard.router)
router.include_router(users.router)
router.include_router(account_moderation.router)
router.include_router(decisions.router)
router.include_router(analytics.router)
router.include_router(moderation.router)
router.include_router(reports.router)
router.include_router(settings_panel.router)
router.include_router(invites.router)
router.include_router(periodic_tasks.router)
router.include_router(premium.router)
router.include_router(app_releases.router)
router.include_router(update.router)
router.include_router(legal_notices.router)
