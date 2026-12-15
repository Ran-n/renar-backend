#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/14 00:22:43.813271
Revised: 2026/12/14 22:43:31.519917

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
from sqlalchemy.orm.exc import StaleDataError

from ..database import constraint_failure, is_foreign_key_violation, is_unique_violation
from .errors import TargetGone

_log = logging.getLogger(__name__)

LIKE = 1
DISLIKE = -1


@dataclass(frozen=True)
class ReactionTarget:
    """The thing being reacted to: its reaction table (`model`), the FK column
    of that table naming the thing (`column`, e.g. `CommentLike.comment_id`),
    the thing's id, and the table's one-reaction-per-user unique constraint
    (`constraint`, e.g. `uq_comment_like`)."""

    model: type
    column: Any
    target_id: int
    constraint: str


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
        try:
            db.commit()
            return True
        except StaleDataError:  # deleted meanwhile (an unreaction, or its target's delete): insert afresh
            db.rollback()
    return _insert(db, target, user_id, value=value)


def _insert(db: Session, target: ReactionTarget, user_id: int, *, value: int) -> bool:
    """The first reaction of `user_id` on `target`. Commits."""
    db.add(target.model(**{target.column.key: target.target_id, "user_id": user_id, "value": value}))
    try:
        db.commit()
    except IntegrityError as exc:
        db.rollback()
        return _refused_insert(exc, target, user_id)
    return True


def _refused_insert(error: IntegrityError, target: ReactionTarget, user_id: int) -> bool:
    """Why the first reaction's insert was refused. A duplicate on the table's
    constraint: the same user's concurrent request inserted it first, so the
    reaction exists (False). A target deleted meanwhile: TargetGone. Any other
    constraint failure is logged and raised."""
    if is_unique_violation(error, target.constraint):
        _log.info(
            "concurrent %s reaction by user %s on %s: kept the first",
            target.model.__tablename__,
            user_id,
            target.target_id,
        )
        return False
    if is_foreign_key_violation(error):
        raise TargetGone(f"{target.model.__tablename__} target {target.target_id} was deleted") from error
    _log.error(
        "%s reaction failed on a constraint that is not a duplicate: %s",
        target.model.__tablename__,
        constraint_failure(error),
    )
    raise error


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
    unbanning counts it again. Callers load the reactions with their users in one
    query (selectinload(...likes).selectinload(...user)), never one per reaction."""
    counted = [r for r in reactions if not r.user.banned]
    return {
        "likes": sum(1 for r in counted if r.value > 0),
        "dislikes": sum(1 for r in counted if r.value < 0),
        "liked_by_me": any(r.user_id == user_id and r.value > 0 for r in counted),
        "disliked_by_me": any(r.user_id == user_id and r.value < 0 for r in counted),
    }
