#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/22 17:53:27.194308
Revised: 2026/12/22 17:53:27.194308

Every account with what it has done, for the operator's ``user-list``
command: titles in its library, reviews, comments, sign-ins, last activity,
panel role and state. ``unused`` marks an account that holds nothing (no
title, review, comment or list) and has no role: the safe ones to delete
when tidying test accounts.
"""

from dataclasses import dataclass
from datetime import datetime

from sqlalchemy import func, select
from sqlalchemy.orm import Session

from ..models import AdminAccount, Comment, LibraryEntry, List, LoginEvent, Review, User


@dataclass(frozen=True)
class AccountRow:
    id: int
    username: str
    created_at: datetime
    last_active_at: datetime | None
    titles: int
    reviews: int
    comments: int
    lists: int
    logins: int
    role: str | None
    email_confirmed: bool
    banned: bool
    deletion_pending: bool

    @property
    def unused(self) -> bool:
        return self.role is None and not (self.titles or self.reviews or self.comments or self.lists)


def _counts(db: Session, user_col) -> dict[int, int]:
    return dict(db.execute(select(user_col, func.count()).group_by(user_col)).all())


def listing(db: Session) -> list[AccountRow]:
    """Every account by id, with one grouped count per table (not one query per account)."""
    titles = _counts(db, LibraryEntry.user_id)
    reviews = _counts(db, Review.user_id)
    comments = _counts(db, Comment.user_id)
    lists = _counts(db, List.user_id)
    logins = _counts(db, LoginEvent.user_id)
    roles = dict(db.execute(select(AdminAccount.user_id, AdminAccount.role)).all())
    return [
        AccountRow(
            id=user.id,
            username=user.username,
            created_at=user.created_at,
            last_active_at=user.last_active_at,
            titles=titles.get(user.id, 0),
            reviews=reviews.get(user.id, 0),
            comments=comments.get(user.id, 0),
            lists=lists.get(user.id, 0),
            logins=logins.get(user.id, 0),
            role=roles.get(user.id),
            email_confirmed=user.email_confirmed,
            banned=user.banned,
            deletion_pending=user.deletion_requested_at is not None,
        )
        for user in db.scalars(select(User).order_by(User.id))
    ]
