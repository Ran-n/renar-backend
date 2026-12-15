#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/30 23:25:00.356823
Revised: 2026/12/15 15:36:28.687490

The role check every admin route passes through (a dependency of the whole
admin router): a moderator's request to a route outside ``_roles``'s table,
or an action on an account that itself has a role, is refused with
``AdminForbidden`` before the route runs.

Signed-out requests and the API token pass untouched: each route's own
``require_admin`` (or ``require_admin_or_api_token``) answers those.
"""

import logging

from fastapi import Depends, Request
from sqlalchemy.orm import Session

from ...database import get_db
from ...models import AdminAccount, AdminRole
from ...users import admin_session
from ._html import _P
from ._roles import SIGN_IN_ROUTES, AdminForbidden, may_open

_log = logging.getLogger(__name__)


def _route_path(request: Request) -> str:
    """The matched route's template without the ``ADMIN_PATH`` prefix."""
    template = getattr(request.scope.get("route"), "path", request.url.path)
    return template.removeprefix(_P)


def _targets_a_role_holder(request: Request, db: Session) -> bool:
    raw = request.path_params.get("user_id")
    if raw is None:
        return False
    # The same int() the route's own parameter goes through (fullwidth digits included),
    # so the id checked is the id acted on; "²" is refused by int(), not a 500.
    try:
        user_id = int(raw)
    except ValueError:
        return False
    return db.get(AdminAccount, user_id) is not None


def enforce_role(request: Request, db: Session = Depends(get_db)) -> None:
    method = "GET" if request.method == "HEAD" else request.method
    path = _route_path(request)
    if (method, path) in SIGN_IN_ROUTES:
        return
    admin = admin_session.read_session(request.cookies.get(admin_session.COOKIE_NAME), db)
    if admin is None or admin.role == AdminRole.admin:
        return
    if not may_open(admin.role, method, path) or (method != "GET" and _targets_a_role_holder(request, db)):
        _log.warning("admin %s (%s) refused: %s %s", admin.username, admin.role, method, request.url.path)
        raise AdminForbidden(admin.username, method, path)


def require_strong(request: Request) -> None:
    """For a route after ``require_admin``: refuse a paired phone's session,
    which didn't type a password and code (pairing phones, recovery codes)."""
    admin = request.state.admin
    if not admin.strong:
        _log.warning("admin %s refused from a phone session: %s %s", admin.username, request.method, request.url.path)
        raise AdminForbidden(admin.username, request.method, _route_path(request), needs_password=True)
