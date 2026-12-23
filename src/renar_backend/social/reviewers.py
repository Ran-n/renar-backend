#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/23 13:09:26.471567
Revised: 2026/12/23 13:09:26.471567

Who may write reviews: the accounts an admin put on the reviewer whitelist.
Read by the review routes, the reviewer mark on profiles and comments, and the
Renar import, which restores reviews only for an account that may write them.
"""

from collections.abc import Iterable

from sqlalchemy.orm import Session

from ..models import ReviewWhitelist


def is_whitelisted_reviewer(user_id: int, db: Session) -> bool:
    return db.query(ReviewWhitelist).filter(ReviewWhitelist.user_id == user_id).first() is not None


def reviewer_ids(db: Session, user_ids: Iterable[int]) -> set[int]:
    """Batched whitelist-membership check for a set of users — one query
    regardless of list size, for callers rendering many authors at once
    (comment threads, review lists, profile batches) so the reviewer badge
    doesn't cost a query per author (see routers/comments.py and routers/social.py)."""
    ids = set(user_ids)
    if not ids:
        return set()
    rows = db.query(ReviewWhitelist.user_id).filter(ReviewWhitelist.user_id.in_(ids)).all()
    return {r[0] for r in rows}
