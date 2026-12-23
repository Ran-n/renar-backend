#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/23 14:51:48.685334
Revised: 2026/12/23 15:00:48.307355

Every badge there is: its code, what it is about, its tiers and their
thresholds. The rules that count towards them are in ``live.py``; their names
in each language are in ``texts.py``.
"""

import enum
from collections.abc import Iterable, Iterator
from dataclasses import dataclass
from itertools import count

BRONZE, SILVER, GOLD = 1, 2, 3
DAYS_PER_YEAR = 365
STREAK_MILESTONES = (7, 30, 100)  # then every full year, without end


class Subject(enum.StrEnum):
    """What one award of a badge is about."""

    none = "none"
    title = "title"


@dataclass(frozen=True)
class Badge:
    """One badge. ``thresholds`` has the count each tier needs, bronze first;
    empty for the daily streak, whose tiers are its milestones in days."""

    code: str
    subject: Subject
    thresholds: tuple[int, ...] = ()

    @property
    def is_streak(self) -> bool:
        return not self.thresholds

    def steps(self) -> Iterator[tuple[int, int]]:
        """(tier, count it needs), lowest first; without end for the streak."""
        if self.is_streak:
            return ((days, days) for days in streak_milestones())
        return enumerate(self.thresholds, start=BRONZE)

    def needed(self, tier: int) -> int:
        """The count that earned ``tier``."""
        return tier if self.is_streak else self.thresholds[tier - 1]

    def opens_card(self, tier: int) -> bool:
        """Whether earning ``tier`` shows the full-screen card. A bronze tier
        that has a silver after it is told only by its notification."""
        return self.is_streak or len(self.thresholds) == 1 or tier > BRONZE


def streak_milestones() -> Iterator[int]:
    yield from STREAK_MILESTONES
    yield from count(DAYS_PER_YEAR, DAYS_PER_YEAR)


ON_AIR = Badge("on_air", Subject.title, (5, 10, 20))
BINGE = Badge("binge", Subject.title, (5, 10, 20))
PREMIERE_NIGHT = Badge("premiere_night", Subject.none, (1, 5, 10))
FINALE = Badge("finale", Subject.none, (1, 5, 10))
DAILY_STREAK = Badge("daily_streak", Subject.none)


def by_code(badges: Iterable[Badge]) -> dict[str, Badge]:
    """``badges`` keyed by code; a code used twice is a bug here, so it is refused."""
    catalog: dict[str, Badge] = {}
    for badge in badges:
        if badge.code in catalog:
            raise ValueError(f"badge code used twice: {badge.code}")
        catalog[badge.code] = badge
    return catalog


CATALOG = by_code((ON_AIR, BINGE, PREMIERE_NIGHT, FINALE, DAILY_STREAK))
