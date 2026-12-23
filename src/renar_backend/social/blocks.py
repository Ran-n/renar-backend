#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/15 00:19:53.243082
Revised: 2026/12/23 13:25:45.530440

User blocks. A block is stored one-way (who blocked whom, because only the
blocker may undo it) but its effect is symmetric: neither side sees the
other's comments, reviews, profile or library, and neither can follow the
other. The rule lives here: `blocked_pair_ids` gives the pairs, and banned
accounts are hidden alongside them by `hidden_filter` (a SQL condition for list
queries, with a banned-user subquery), `hidden_among` (the hidden ids in a set,
one query) and `is_hidden` (one user, for a single item).
"""

import logging
from datetime import datetime

from sqlalchemy import and_, func, select
from sqlalchemy.exc import IntegrityError
from sqlalchemy.orm import Session

from ..database import constraint_failure, is_foreign_key_violation, is_unique_violation
from ..models import Follow, User, UserBlock
from .errors import TargetGone

_log = logging.getLogger(__name__)


def lock_pair(db: Session, one_id: int, other_id: int) -> None:
    """Holds the pair's advisory lock until the transaction ends. Following
    and blocking both take it before they look, so a follow can't check "no
    block" while a block between the two is being made, and then land after
    the block deleted the follows. The two-key form, ids in order: one lock
    per pair whichever side acts, in a key space nothing else uses."""
    low, high = sorted((one_id, other_id))
    db.execute(select(func.pg_advisory_xact_lock(low, high)))


def blocked_pair_ids(db: Session, me_id: int) -> set[int]:
    """Every user id on the other side of a block with `me_id`, whichever of
    the two made it. One query."""
    rows = db.execute(
        select(UserBlock.blocker_id, UserBlock.blocked_id).where(
            (UserBlock.blocker_id == me_id) | (UserBlock.blocked_id == me_id)
        )
    ).all()
    return {blocked if blocker == me_id else blocker for blocker, blocked in rows}


def hidden_filter(db: Session, me_id: int, column):
    """A SQL condition keeping the rows whose `column` user is neither blocked with
    `me_id` (either way) nor banned. The banned part is a subquery, so its cost
    doesn't grow with the number of bans; unbanning an account shows it again."""
    banned = select(User.id).where(User.banned.is_(True))
    return and_(column.not_in(list(blocked_pair_ids(db, me_id))), column.not_in(banned))


def hidden_among(db: Session, me_id: int, user_ids) -> set[int]:
    """The ids in `user_ids` hidden from `me_id` (blocked either way, or banned):
    one query for the banned ones among them."""
    ids = set(user_ids)
    if not ids:
        return set()
    banned = set(db.scalars(select(User.id).where(User.id.in_(ids), User.banned.is_(True))))
    return (blocked_pair_ids(db, me_id) & ids) | banned


def is_hidden(db: Session, me_id: int, user_id: int) -> bool:
    """Whether one user is hidden from `me_id` (see hidden_among)."""
    return user_id in hidden_among(db, me_id, [user_id])


def block_user(db: Session, blocker_id: int, blocked_id: int, *, made_at: datetime | None = None) -> bool:
    """`blocker_id` blocks `blocked_id`, and any follow between the two (both
    directions) is deleted in the same transaction. Commits. Returns whether
    a new block was made (False when it already existed). `made_at` is when it was
    first made, for one an import restores; now, when not given."""
    lock_pair(db, blocker_id, blocked_id)
    already = db.query(UserBlock).filter(UserBlock.blocker_id == blocker_id, UserBlock.blocked_id == blocked_id).first()
    if already is not None:
        return False
    db.add(UserBlock(blocker_id=blocker_id, blocked_id=blocked_id, created_at=made_at))
    db.query(Follow).filter(
        ((Follow.follower_id == blocker_id) & (Follow.followed_id == blocked_id))
        | ((Follow.follower_id == blocked_id) & (Follow.followed_id == blocker_id))
    ).delete(synchronize_session=False)
    try:
        db.commit()
    except IntegrityError as exc:
        db.rollback()
        return _refused_block(exc, blocker_id, blocked_id)
    _log.info("user %s blocked user %s", blocker_id, blocked_id)
    return True


def _refused_block(error: IntegrityError, blocker_id: int, blocked_id: int) -> bool:
    """Why a block's insert was refused. A duplicate on the pair's constraint:
    the same user's concurrent request made the block first, and its transaction
    removed the follows, so nothing is left to do (False). The blocked user
    deleted meanwhile: TargetGone. Any other constraint failure is logged and raised."""
    if is_unique_violation(error, "uq_user_block_pair"):
        _log.info("concurrent block of user %s by user %s: kept the first", blocked_id, blocker_id)
        return False
    if is_foreign_key_violation(error):
        raise TargetGone(f"user {blocked_id} was deleted") from error
    _log.error("block failed on a constraint that is not a duplicate: %s", constraint_failure(error))
    raise error


def unblock_user(db: Session, blocker_id: int, blocked_id: int) -> bool:
    """Undo `blocker_id`'s block of `blocked_id`. Follows the block deleted
    are not restored. Commits. Returns whether a block was removed."""
    block = db.query(UserBlock).filter(UserBlock.blocker_id == blocker_id, UserBlock.blocked_id == blocked_id).first()
    if block is None:
        return False
    db.delete(block)
    db.commit()
    _log.info("user %s unblocked user %s", blocker_id, blocked_id)
    return True
