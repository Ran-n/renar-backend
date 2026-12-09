#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/14 00:22:43.813271
Revised: 2026/12/07 15:39:11.896500

Like/dislike reactions, shared by every reactable thing (comments, reviews).

A reaction table has one row per (target, user) with `value` +1 (like) or
-1 (dislike): reacting the other way flips that row instead of adding a
second one, so a user can never both like and dislike the same target.
"""

import logging
from dataclasses import dataclass
from typing import Any

from sqlalchemy.exc import IntegrityError
from sqlalchemy.orm import Session

_log = logging.getLogger(__name__)

LIKE = 1
DISLIKE = -1


@dataclass(frozen=True)
class ReactionTarget:
    """The thing being reacted to: its reaction table (`model`), the FK column
    of that table naming the thing (`column`, e.g. `CommentLike.comment_id`),
    and the thing's id."""

    model: type
    column: Any
    target_id: int


def set_reaction(db: Session, target: ReactionTarget, user_id: int, *, value: int) -> bool:
    """Upsert `user_id`'s reaction on `target` to `value`. Commits.

    Returns whether anything changed, so the caller knows whether to
    announce it. The caller checks the target exists first.
    """
    model = target.model
    existing = db.query(model).filter(target.column == target.target_id, model.user_id == user_id).first()
    if existing is not None:
        if existing.value == value:
            return False
        existing.value = value
        db.commit()
        return True
    db.add(model(**{target.column.key: target.target_id, "user_id": user_id, "value": value}))
    try:
        db.commit()
    except IntegrityError:
        # the same user's concurrent request inserted the row first: the
        # reaction exists, which is what this call wanted
        db.rollback()
        _log.info(
            "concurrent %s reaction by user %s on %s: kept the first", model.__tablename__, user_id, target.target_id
        )
        return False
    return True


def clear_reaction(db: Session, target: ReactionTarget, user_id: int, *, value: int) -> bool:
    """Remove `user_id`'s reaction on `target`, but only if it currently
    is `value`: un-liking must not retract an existing dislike. Commits.
    Returns whether a row was removed."""
    model = target.model
    reaction = db.query(model).filter(target.column == target.target_id, model.user_id == user_id).first()
    if reaction is None or reaction.value != value:
        return False
    db.delete(reaction)
    db.commit()
    return True


def reaction_counts(reactions: list, user_id: int) -> dict:
    """The four reaction fields every reactable API object carries. A banned
    account's reaction is left out of the counts (its row needs `user` loaded);
    unbanning counts it again."""
    counted = [r for r in reactions if not r.user.banned]
    return {
        "likes": sum(1 for r in counted if r.value > 0),
        "dislikes": sum(1 for r in counted if r.value < 0),
        "liked_by_me": any(r.user_id == user_id and r.value > 0 for r in counted),
        "disliked_by_me": any(r.user_id == user_id and r.value < 0 for r in counted),
    }
