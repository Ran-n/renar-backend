#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/23 14:51:51.834589
Revised: 2026/12/23 15:00:49.506251

Writing badges: the tiers a tally has reached, each once, with the
notification that tells the user; and their daily streak. Nothing here commits.
"""

import logging
from dataclasses import dataclass
from datetime import datetime

from sqlalchemy import func, select
from sqlalchemy.dialects.postgresql import insert
from sqlalchemy.orm import Session

from ..badge_models import UserBadge, UserStreak
from ..models import Notification, Title, User, utcnow
from . import texts
from .catalog import Badge
from .live import Tally
from .streak import Run

_log = logging.getLogger("renar_backend.badges")
NOTIFICATION_KIND = "badge_earned"


@dataclass(frozen=True)
class Award:
    """One tier of one badge, reached at ``earned_at``."""

    badge: Badge
    title_id: int | None
    tier: int
    earned_at: datetime


def reached_tiers(tally: Tally) -> list[Award]:
    """The tiers ``tally`` is enough for, lowest first."""
    awards = []
    for tier, needed in tally.badge.steps():
        if needed > len(tally.reached):
            break
        awards.append(Award(tally.badge, tally.title_id, tier, tally.reached[needed - 1]))
    return awards


def new_awards(db: Session, user_id: int, tallies: list[Tally]) -> list[Award]:
    """The tiers reached that the user doesn't have yet."""
    rows = db.execute(
        select(UserBadge.badge_code, UserBadge.title_id, UserBadge.tier).where(UserBadge.user_id == user_id)
    )
    held = {tuple(row) for row in rows}
    reached = [award for tally in tallies for award in reached_tiers(tally)]
    return [award for award in reached if (award.badge.code, award.title_id, award.tier) not in held]


def award(db: Session, user: User, earned: Award) -> bool:
    """Give the tier and tell the user. False, with nothing written, when they
    have it already: the insert itself decides, so a race can't tell them twice."""
    if not _insert(db, user.id, earned, seen_at=None):
        return False
    title = db.get(Title, earned.title_id) if earned.title_id is not None else None
    text = texts.message(user.language, earned.badge, earned.tier, about=title.title if title else None)
    db.add(Notification(user_id=user.id, kind=NOTIFICATION_KIND, title=text.title, body=text.body))
    return True


def award_silently(db: Session, user: User, earned: Award) -> bool:
    """Give a tier earned before badges existed: on the shelf at once, already
    seen, with no notification and no card."""
    return _insert(db, user.id, earned, seen_at=utcnow())


def _insert(db: Session, user_id: int, earned: Award, *, seen_at: datetime | None) -> bool:
    row = (
        insert(UserBadge)
        .values(
            user_id=user_id,
            badge_code=earned.badge.code,
            title_id=earned.title_id,
            tier=earned.tier,
            earned_at=earned.earned_at,
            seen_at=seen_at,
        )
        .on_conflict_do_nothing(constraint="uq_user_badge_tier")
        .returning(UserBadge.id)  # psycopg reports no rowcount for ON CONFLICT
    )
    if db.execute(row).scalar() is None:
        return False
    _log.info("badge awarded: user=%s badge=%s tier=%s", user_id, earned.badge.code, earned.tier)
    return True


def save_streak(db: Session, user_id: int, run: Run | None) -> None:
    """Store the user's run. The longest never goes down; without a single day
    left (every watch was unmarked) the current run is over."""
    if run is None:
        db.query(UserStreak).filter(UserStreak.user_id == user_id).update({"run_days": 0})
        return
    row = insert(UserStreak).values(user_id=user_id, last_day=run.last_day, run_days=run.run_days, longest=run.longest)
    db.execute(
        row.on_conflict_do_update(
            index_elements=[UserStreak.user_id],
            set_={
                "last_day": row.excluded.last_day,
                "run_days": row.excluded.run_days,
                "longest": func.greatest(UserStreak.longest, row.excluded.longest),
            },
        )
    )
