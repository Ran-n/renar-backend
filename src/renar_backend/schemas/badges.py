#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/23 14:51:52.813193
Revised: 2026/12/29 15:33:59.420462

Badge schemas: the catalog, a shelf, the progress and the showcase.
"""

from datetime import datetime
from typing import Annotated

from pydantic import BaseModel, Field

from ..badge_models import SHOWCASE_MAX
from ..badges.catalog import Subject
from .common import PG_INT32_MAX

_BadgeId = Annotated[int, Field(ge=1, le=PG_INT32_MAX)]
SEEN_MAX = 500


class BadgeKindOut(BaseModel):
    """One badge of GET /badges/catalog. ``thresholds`` has the count each level
    needs, lowest first; the daily streak's are its milestones in days, and it
    goes on every full year. ``days`` is the window of each level in days, empty
    where it doesn't matter; only the Rust server has it."""

    code: str
    subject: Subject
    thresholds: list[int]
    days: list[int] = []


class BadgeTitleOut(BaseModel):
    id: int
    title: str


class BadgeOut(BaseModel):
    """One earned tier. ``count`` is what it took: episodes, shows or days.

    The Rust server alone has the rest: ``rank``, the level of a streak, whose
    ``tier`` is its days; ``days``, the window of a binge's level; ``top_tier``,
    the highest level the show has episodes enough for; and ``is_complete``,
    whether it is that one and its owner has everything the show allows."""

    id: int
    code: str
    tier: int
    count: int
    earned_at: datetime
    title: BadgeTitleOut | None = None
    rank: int | None = None
    days: int | None = None
    top_tier: int | None = None
    is_complete: bool = False


class MyBadgeOut(BadgeOut):
    seen: bool


class StreakOut(BaseModel):
    current: int
    longest: int


class BadgeShelfOut(BaseModel):
    """GET /users/{user_id}/badges."""

    badges: list[BadgeOut]
    streak: StreakOut


class MyBadgeShelfOut(BaseModel):
    """GET /badges/mine."""

    badges: list[MyBadgeOut]
    streak: StreakOut


class BadgesSeen(BaseModel):
    ids: list[_BadgeId] = Field(max_length=SEEN_MAX)


class BadgesSeenOut(BaseModel):
    """``ignored`` counts the ids that aren't the caller's."""

    marked: int
    ignored: int


class BadgeProgressOut(BaseModel):
    """How far the caller is: ``count`` now, and the ``next_threshold`` to
    reach (null at the top tier), within ``next_days`` where that matters (only
    the Rust server says so). For a badge about a title, the title they are
    furthest with; for the daily streak, the current run."""

    code: str
    count: int
    next_threshold: int | None
    next_days: int | None = None
    title: BadgeTitleOut | None = None


class BadgeShowcaseSet(BaseModel):
    badge_ids: list[_BadgeId] = Field(max_length=SHOWCASE_MAX)
