#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/23 12:34:11.948799
Revised: 2026/12/23 12:34:11.948799

What is left of a comment when its author deletes their account: nothing, unless
another person replied beneath it. Then the comment stays as a placeholder (no
author, no text, no likes or reports) that holds those replies, so deleting an
account never deletes somebody else's writing. A comment deleted on its own, by
its author or a moderator, still takes its replies with it (routers/comments.py,
moderation/content_measures.py).

A placeholder goes with the last reply beneath it: whoever deletes a comment
calls prune_placeholders with the comment it answered.
"""

import logging
from collections import defaultdict
from collections.abc import Iterable
from dataclasses import dataclass

from sqlalchemy import select
from sqlalchemy.orm import Session

from ..models import Comment, CommentLike, CommentReport

_log = logging.getLogger(__name__)

# Rows per bulk statement: bounds each one's IN list and how long it holds its locks.
_BATCH = 500


@dataclass(frozen=True)
class _Node:
    id: int
    parent_id: int | None
    user_id: int | None


def _tree(db: Session, user_id: int) -> dict[int, _Node]:
    """The user's comments and every reply beneath them, by anyone."""
    own = select(Comment.id).where(Comment.user_id == user_id)
    walk = own.cte("comment_tree", recursive=True)
    tree = walk.union(select(Comment.id).join(walk, Comment.parent_id == walk.c.id))
    rows = db.execute(select(Comment.id, Comment.parent_id, Comment.user_id).join(tree, tree.c.id == Comment.id))
    return {row.id: _Node(row.id, row.parent_id, row.user_id) for row in rows}


def _kept(tree: dict[int, _Node], user_id: int) -> set[int]:
    """The comments that stay: other people's, and whatever they hang from."""
    kept: set[int] = set()
    for node in tree.values():
        if node.user_id in (None, user_id):
            continue
        above: _Node | None = node
        while above is not None and above.id not in kept:
            kept.add(above.id)
            above = tree.get(above.parent_id)
    return kept


def _leaves_first(tree: dict[int, _Node], ids: set[int]) -> list[list[int]]:
    """``ids`` in batches of one depth each, the deepest first, so no parent is
    deleted while a reply still points at it."""
    depths: dict[int, int] = {}
    for start in ids:
        path = []
        at: int | None = start
        while at in tree and at not in depths:
            path.append(at)
            at = tree[at].parent_id
        depth = depths.get(at, -1)
        for comment_id in reversed(path):
            depth += 1
            depths[comment_id] = depth
    levels: dict[int, list[int]] = defaultdict(list)
    for comment_id in ids:
        levels[depths[comment_id]].append(comment_id)
    return [batch for depth in sorted(levels, reverse=True) for batch in _batches(levels[depth])]


def _batches(ids: list[int]) -> list[list[int]]:
    return [ids[start : start + _BATCH] for start in range(0, len(ids), _BATCH)]


def _clear_reactions(db: Session, ids: list[int]) -> None:
    db.query(CommentLike).filter(CommentLike.comment_id.in_(ids)).delete(synchronize_session=False)
    db.query(CommentReport).filter(CommentReport.comment_id.in_(ids)).delete(synchronize_session=False)


def remove_comments_of(db: Session, user_id: int) -> None:
    """Delete everything the user wrote in comments, for their account's
    deletion. Doesn't commit."""
    tree = _tree(db, user_id)
    kept = _kept(tree, user_id)
    for batch in _leaves_first(tree, tree.keys() - kept):
        _clear_reactions(db, batch)
        db.query(Comment).filter(Comment.id.in_(batch)).delete(synchronize_session=False)
    blanked = [comment_id for comment_id in kept if tree[comment_id].user_id == user_id]
    for batch in _batches(blanked):
        _clear_reactions(db, batch)
        db.query(Comment).filter(Comment.id.in_(batch)).update({"user_id": None, "text": ""}, synchronize_session=False)
    # a deleted comment may have been the last reply under somebody else's placeholder
    prune_placeholders(db, {node.parent_id for node in tree.values() if node.parent_id not in tree})
    if blanked:
        _log.info("kept %d comments of user id=%s as placeholders for the replies beneath", len(blanked), user_id)


def prune_placeholders(db: Session, comment_ids: Iterable[int | None]) -> None:
    """Delete each of these comments that is a placeholder nothing hangs from
    any more, then the placeholders above it left empty by that. Doesn't commit."""
    waiting = {comment_id for comment_id in comment_ids if comment_id is not None}
    while waiting:
        # Locked before the replies are looked for: of two replies deleted at the same
        # moment, the second waits here and then sees the first one gone.
        placeholders = db.execute(
            select(Comment.id, Comment.parent_id)
            .where(Comment.id.in_(waiting), Comment.user_id.is_(None))
            .order_by(Comment.id)
            .with_for_update()
        ).all()
        answered = set(db.scalars(select(Comment.parent_id).where(Comment.parent_id.in_(waiting))))
        empty = [row for row in placeholders if row.id not in answered]
        if empty:
            db.query(Comment).filter(Comment.id.in_([row.id for row in empty])).delete(synchronize_session=False)
        waiting = {row.parent_id for row in empty if row.parent_id is not None}
