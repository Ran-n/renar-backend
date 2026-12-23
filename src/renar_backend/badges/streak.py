#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/23 14:51:51.972807
Revised: 2026/12/23 15:00:49.785957

Runs of consecutive days: the one implementation behind the daily-streak badge
and the statistics page. Pure; which days count is the caller's choice.
"""

from collections.abc import Iterable
from dataclasses import dataclass
from datetime import date


@dataclass(frozen=True)
class Run:
    """The run that ends on ``last_day``, and the longest one ever."""

    last_day: date
    run_days: int
    longest: int

    def current(self, today: date) -> int:
        """The days in a row as of ``today``: alive until the end of the day
        after the last one, else 0."""
        return self.run_days if (today - self.last_day).days <= 1 else 0


def run_lengths(days: Iterable[date]) -> list[tuple[date, int]]:
    """Each distinct day in order, with the length of the run it ends."""
    lengths: list[tuple[date, int]] = []
    for day in sorted(set(days)):
        goes_on = bool(lengths) and (day - lengths[-1][0]).days == 1
        lengths.append((day, lengths[-1][1] + 1 if goes_on else 1))
    return lengths


def last_run(days: Iterable[date]) -> Run | None:
    """The latest run and the longest one, or None without a single day."""
    lengths = run_lengths(days)
    if not lengths:
        return None
    last_day, run_days = lengths[-1]
    return Run(last_day, run_days, max(length for _day, length in lengths))


def streaks(days: Iterable[date], today: date) -> tuple[int, int]:
    """(current, longest). ``today`` is the caller's local day, so a streak
    stays alive until the end of their day, not the UTC day."""
    run = last_run(days)
    return (run.current(today), run.longest) if run else (0, 0)
