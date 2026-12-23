#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/23 14:51:52.813193
Revised: 2026/12/23 15:00:45.835472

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
    """One badge of GET /badges/catalog. ``thresholds`` has the count each tier
    needs, bronze first; the daily streak's are its first milestones in days,
    and it goes on every 365."""

    code: str
    subject: Subject
    thresholds: list[int]


class BadgeTitleOut(BaseModel):
    id: int
    title: str


class BadgeOut(BaseModel):
    """One earned tier. ``count`` is what it took: episodes, shows or days."""

    id: int
    code: str
    tier: int
    count: int
    earned_at: datetime
    title: BadgeTitleOut | None = None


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
    reach (null at the top tier). For a badge about a title, the title they are
    furthest with; for the daily streak, the current run."""

    code: str
    count: int
    next_threshold: int | None
    title: BadgeTitleOut | None = None


class BadgeShowcaseSet(BaseModel):
    badge_ids: list[_BadgeId] = Field(max_length=SHOWCASE_MAX)
