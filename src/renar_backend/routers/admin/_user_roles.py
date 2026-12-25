#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/07 14:32:04.483190
Revised: 2026/12/26 00:42:09.168625

Which accounts have a panel role, for the Users pages: one query for a page
of ids, and the pill each role shows beside the username (styled by
``.role-pill`` in _html.py's page CSS). Also which accounts a viewer can't
act on, so the moderation lists show it no button that would only answer 403.
"""

import html

from sqlalchemy import select
from sqlalchemy.orm import Session, aliased

from ...models import AdminAccount, AdminRole, Comment
from ...users.admin_session import AdminUser


def roles_of(db: Session, user_ids: list[int]) -> dict[int, str]:
    """``{user id: role}`` for the ids that have a role."""
    if not user_ids:
        return {}
    rows = db.execute(select(AdminAccount.user_id, AdminAccount.role).where(AdminAccount.user_id.in_(user_ids)))
    return {user_id: str(getattr(role, "value", role)) for user_id, role in rows}


def out_of_reach(db: Session, viewer_role: str, user_ids: list[int]) -> frozenset[int]:
    """The ids among ``user_ids`` whose account, comments, reviews and decisions
    ``viewer_role`` may not act on (enforced by _guard.py): for a moderator,
    everyone with a role."""
    return frozenset() if viewer_role == AdminRole.admin else frozenset(roles_of(db, user_ids))


def undeletable_comments(db: Session, viewer: AdminUser, comment_ids: list[int]) -> frozenset[int]:
    """The ids among ``comment_ids`` ``viewer`` may not delete although their author has no role
    (enforced by _guard.py): for a moderator, those with a reply beneath, at any depth, by
    somebody else with a role, which would go with them."""
    if viewer.role == AdminRole.admin:
        return frozenset()
    beneath = (
        select(Comment.parent_id.label("top_id"), Comment.id, Comment.user_id)
        .where(Comment.parent_id.in_(comment_ids))
        .cte(name="beneath", recursive=True)
    )
    reply = aliased(Comment)
    beneath = beneath.union_all(
        select(beneath.c.top_id, reply.id, reply.user_id).where(reply.parent_id == beneath.c.id)
    )
    stmt = select(beneath.c.top_id).join(AdminAccount, AdminAccount.user_id == beneath.c.user_id)
    return frozenset(db.scalars(stmt.where(AdminAccount.user_id != viewer.user_id)))


def role_pill(role: str | None) -> str:
    """The role's pill, or nothing for an account without one."""
    if not role:
        return ""
    name = html.escape(role)
    return f'<span class="pill role-pill role-{name}" title="panel role: {name}">{name}</span>'
