#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/23 14:51:47.845110
Revised: 2026/12/23 15:00:45.617944

Tables of the badges (item 95): the tiers a user has earned, with the ones they
show first, and their daily streak. The rules that award them
live in ``badges/``; ``docs/badges-and-wrapped.md`` has the design.
"""

from datetime import date, datetime

from sqlalchemy import CheckConstraint, Date, DateTime, ForeignKey, Integer, String, UniqueConstraint
from sqlalchemy.orm import Mapped, mapped_column

from .database import Base

SHOWCASE_MAX = 6


class UserBadge(Base):
    """One row = one tier of one badge a user earned, about one title where the
    badge is about one. Each tier has its own row, so bronze keeps
    its date when silver arrives. Never revoked.

    BCNF: the unique key determines every other column. ``badge_code`` decides
    whether there is a title; the catalog (badges/catalog.py) holds that.
    ``tier`` is 1 to 3 (bronze, silver, gold), 1 for a badge without tiers, and
    the days of the milestone for the daily streak.
    """

    __tablename__ = "user_badges"
    __table_args__ = (
        UniqueConstraint(
            "user_id",
            "badge_code",
            "title_id",
            "tier",
            name="uq_user_badge_tier",
            postgresql_nulls_not_distinct=True,
        ),
        UniqueConstraint("user_id", "showcase_position", name="uq_user_badge_showcase"),
        CheckConstraint("tier >= 1", name="ck_user_badge_tier"),
        CheckConstraint(f"showcase_position BETWEEN 1 AND {SHOWCASE_MAX}", name="ck_user_badge_showcase"),
    )

    id: Mapped[int] = mapped_column(primary_key=True)
    user_id: Mapped[int] = mapped_column(ForeignKey("users.id", ondelete="CASCADE"))
    badge_code: Mapped[str] = mapped_column(String(40))
    title_id: Mapped[int | None] = mapped_column(ForeignKey("titles.id", ondelete="CASCADE"), nullable=True, index=True)
    tier: Mapped[int] = mapped_column(Integer)
    # When the tier was reached: the time of the watch that completed it.
    earned_at: Mapped[datetime] = mapped_column(DateTime(timezone=True))
    # NULL until the app has shown it, or for good on a badge that opens no card.
    seen_at: Mapped[datetime | None] = mapped_column(DateTime(timezone=True), nullable=True)
    # Its place among the badges the user shows first (premium). Kept when premium lapses, but not applied.
    showcase_position: Mapped[int | None] = mapped_column(Integer, nullable=True)


class UserStreak(Base):
    """A user's daily streak: their last local day with a tapped watch, the
    days in a row up to it, and the longest run ever. Stored, not derived:
    ``longest`` stays when a watch behind it is unmarked later."""

    __tablename__ = "user_streaks"
    __table_args__ = (
        CheckConstraint("run_days >= 0", name="ck_user_streak_run"),
        CheckConstraint("longest >= run_days", name="ck_user_streak_longest"),
    )

    user_id: Mapped[int] = mapped_column(ForeignKey("users.id", ondelete="CASCADE"), primary_key=True)
    last_day: Mapped[date] = mapped_column(Date)
    run_days: Mapped[int] = mapped_column(Integer)
    longest: Mapped[int] = mapped_column(Integer)
