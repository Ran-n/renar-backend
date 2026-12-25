#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/30 23:25:00.356823
Revised: 2026/12/26 00:42:09.140046

The role check every admin route passes through (a dependency of the whole
admin router): a moderator's request to a route outside ``_roles``'s table,
or an action on an account that itself has a role or on its comments,
reviews and decisions, or deleting a comment that somebody else with a role
replied under (the replies go with it), is refused with ``AdminForbidden`` before the route runs.

Signed-out requests and the API token pass untouched: each route's own
``require_admin`` (or ``require_admin_or_api_token``) answers those.
"""

import logging

from fastapi import Depends, Request
from pydantic import TypeAdapter, ValidationError
from sqlalchemy import select
from sqlalchemy.orm import Session

from ...database import get_db
from ...models import AdminAccount, AdminRole, Comment, ModerationDecision, Review
from ...users import admin_session
from ._html import _P
from ._roles import SIGN_IN_ROUTES, AdminForbidden, may_open
from ._user_roles import undeletable_comments

_log = logging.getLogger(__name__)

# What FastAPI validates an ``int`` path parameter with.
_ROUTE_INT = TypeAdapter(int)
# Path parameters naming a row that belongs to an account, and its table.
_OWNED = {"comment_id": Comment, "review_id": Review, "decision_id": ModerationDecision}
_DELETE_COMMENT = "/comments/{comment_id}/delete"


def _route_path(request: Request) -> str:
    """The matched route's template without the ``ADMIN_PATH`` prefix."""
    template = getattr(request.scope.get("route"), "path", request.url.path)
    return template.removeprefix(_P)


def _path_id(request: Request, name: str) -> int | None:
    """The id in the path parameter ``name``, None when it isn't a number.
    Read by the validator that reads the route's own ``int`` parameter, so the id
    checked is the id acted on whatever its spelling ("5.0", " 5", "+5"); what
    it refuses here, the route refuses with its 422."""
    try:
        return _ROUTE_INT.validate_python(request.path_params[name])
    except ValidationError:
        return None


def _target_account(request: Request, db: Session) -> int | None:
    """The account a request acts on: the one it names, or the author of the
    comment, review or decision it names. None when there is none (no such
    row: the route's own 404; a decision whose account is deleted)."""
    if "user_id" in request.path_params:
        return _path_id(request, "user_id")
    for name, model in _OWNED.items():
        if name in request.path_params:
            row_id = _path_id(request, name)
            return None if row_id is None else db.scalar(select(model.user_id).where(model.id == row_id))
    return None


def _targets_a_role_holder(request: Request, db: Session) -> bool:
    user_id = _target_account(request, db)
    return user_id is not None and db.get(AdminAccount, user_id) is not None


def _deletes_a_role_holders_reply(request: Request, db: Session, admin: admin_session.AdminUser) -> bool:
    comment_id = _path_id(request, "comment_id") if _route_path(request) == _DELETE_COMMENT else None
    return comment_id is not None and bool(undeletable_comments(db, admin, [comment_id]))


def _reaches_a_role_holder(request: Request, db: Session, admin: admin_session.AdminUser) -> bool:
    return _targets_a_role_holder(request, db) or _deletes_a_role_holders_reply(request, db, admin)


def enforce_role(request: Request, db: Session = Depends(get_db)) -> None:
    method = "GET" if request.method == "HEAD" else request.method
    path = _route_path(request)
    if (method, path) in SIGN_IN_ROUTES:
        return
    admin = admin_session.read_session(request.cookies.get(admin_session.COOKIE_NAME), db)
    if admin is None or admin.role == AdminRole.admin:
        return
    if not may_open(admin.role, method, path) or (method != "GET" and _reaches_a_role_holder(request, db, admin)):
        _log.warning("admin %s (%s) refused: %s %s", admin.username, admin.role, method, request.url.path)
        raise AdminForbidden(admin.username, method, path)
