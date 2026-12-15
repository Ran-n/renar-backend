#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/07/12 20:00:00.000000
Revised: 2026/12/14 03:00:19.771604

Thread-root resolution for comments. Only a root comment (parent_id is
NULL) stores title_id/season/episode; a reply's scope is the thread it
belongs to, not an independent fact about the reply itself, so it is
derived by walking parent_id up to the root instead of being copied onto
every row (see docs/design-decisions.md, "Comment replies").
"""

import logging
from collections import defaultdict

from sqlalchemy import func, select
from sqlalchemy.orm import Session, aliased, selectinload

from ..models import Comment, CommentLike

_log = logging.getLogger(__name__)
# The replies one page of a thread loads at most (on top of its roots). Each one is an
# ORM row with its author, likes and reports, so a page is bounded rather than a whole
# popular thread. A page this big is far past anything a reader scrolls through.
THREAD_REPLY_CAP = 1000


def ancestor_depth(db: Session, comment: Comment) -> int:
    """Number of ancestors above `comment` (0 for a root comment). Used to cap
    reply nesting at creation time, matching the read-side cap in
    routers.comments._comment_out."""
    if comment.parent_id is None:
        return 0
    base = (
        select(Comment.id, Comment.parent_id)
        .where(Comment.id == comment.parent_id)
        .cte(name="comment_depth", recursive=True)
    )
    parent = aliased(Comment)
    ancestry = base.union_all(select(parent.id, parent.parent_id).where(parent.id == base.c.parent_id))
    return db.execute(select(func.count()).select_from(ancestry)).scalar_one()


def resolve_root_scope(db: Session, comment: Comment) -> tuple[int, int | None, int | None]:
    """(title_id, season, episode) of the thread `comment` belongs to."""
    if comment.title_id is not None:
        return comment.title_id, comment.season, comment.episode

    base = (
        select(Comment.id, Comment.parent_id, Comment.title_id, Comment.season, Comment.episode)
        .where(Comment.id == comment.parent_id)
        .cte(name="comment_ancestry", recursive=True)
    )
    parent = aliased(Comment)
    ancestry = base.union_all(
        select(parent.id, parent.parent_id, parent.title_id, parent.season, parent.episode).where(
            parent.id == base.c.parent_id
        )
    )
    # every reply's ancestry ends at a root, and ck_comments_root_has_title
    # guarantees that root has a title: .one() can only fail on a corrupt row
    row = db.execute(
        select(ancestry.c.title_id, ancestry.c.season, ancestry.c.episode).where(ancestry.c.title_id.isnot(None))
    ).one()
    return row.title_id, row.season, row.episode


Scope = tuple[int, int | None, int | None]


def root_scopes(db: Session, comments: list[Comment]) -> dict[int, Scope]:
    """resolve_root_scope for many comments in one recursive query (an
    export holds thousands): each reply's ancestry is walked up to its root,
    carrying which comment it started from."""
    scopes = {c.id: (c.title_id, c.season, c.episode) for c in comments if c.title_id is not None}
    reply_ids = [c.id for c in comments if c.title_id is None]
    if not reply_ids:
        return scopes
    start = aliased(Comment)
    base = (
        select(start.id.label("origin"), start.parent_id, start.title_id, start.season, start.episode)
        .where(start.id.in_(reply_ids))
        .cte(name="reply_ancestry", recursive=True)
    )
    parent = aliased(Comment)
    ancestry = base.union_all(
        select(base.c.origin, parent.parent_id, parent.title_id, parent.season, parent.episode).where(
            parent.id == base.c.parent_id, base.c.title_id.is_(None)
        )
    )
    found = select(ancestry.c.origin, ancestry.c.title_id, ancestry.c.season, ancestry.c.episode).where(
        ancestry.c.title_id.isnot(None)
    )
    # Every reply reaches a root: ck_comments_root_has_title makes a
    # parentless comment without a title impossible.
    for origin, title_id, season, episode in db.execute(found):
        scopes[origin] = (title_id, season, episode)
    return scopes


def load_thread(db: Session, root_ids: list[int]) -> tuple[dict[int, Comment], dict[int | None, list[Comment]]]:
    """Every comment in the threads rooted at `root_ids` — the roots plus
    every nested reply, arbitrarily deep — fetched in one recursive query
    with author/likes/reports eager-loaded.

    routers.comments._comment_out used to walk Comment.replies/.author/
    .likes/.reports directly, which are all lazy relationships: rendering a
    page of 100 root comments with replies fired on the order of 100s-1000s
    of queries. Returns (comments_by_id, children_by_parent_id) so the
    caller can rebuild the reply tree in Python without touching those
    relationships at all.
    """
    if not root_ids:
        return {}, {}
    base = select(Comment.id, Comment.created_at).where(Comment.id.in_(root_ids)).cte(name="thread_ids", recursive=True)
    child = aliased(Comment)
    ids_cte = base.union_all(select(child.id, child.created_at).where(child.parent_id == base.c.id))
    # The walk returns ids only, cheap even for a long thread. The roots come first and
    # the replies oldest first, so a kept reply's parent is always kept too (a reply is
    # written after its parent); past THREAD_REPLY_CAP the newest replies are left out.
    limit = len(root_ids) + THREAD_REPLY_CAP
    ordered = (
        select(ids_cte.c.id)
        .order_by(ids_cte.c.id.in_(root_ids).desc(), ids_cte.c.created_at, ids_cte.c.id)
        .limit(limit + 1)  # one more, to tell a page that reached the cap from one that filled it
    )
    all_ids = db.execute(ordered).scalars().all()
    if len(all_ids) > limit:
        _log.info("a thread page reached the reply cap of %s: its newest replies are not shown", THREAD_REPLY_CAP)
        all_ids = all_ids[:limit]
    comments = (
        db.query(Comment)
        .options(
            selectinload(Comment.author),
            selectinload(Comment.likes).selectinload(CommentLike.user),
            selectinload(Comment.reports),
        )
        .filter(Comment.id.in_(all_ids))
        .order_by(Comment.created_at)
        .all()
    )
    by_id = {c.id: c for c in comments}
    children_by_parent: dict[int | None, list[Comment]] = defaultdict(list)
    for c in comments:
        children_by_parent[c.parent_id].append(c)
    return by_id, children_by_parent
