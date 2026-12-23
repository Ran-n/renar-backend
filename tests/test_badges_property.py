#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/23 14:54:26.596808
Revised: 2026/12/23 15:00:46.955838

The streak and the binge window against brute force, over random days and times.
"""

from datetime import date, timedelta

import pytest
from _badge_helpers import EVENING, seen
from hypothesis import given
from hypothesis import strategies as st

from renar_backend.badges.live import BINGE_WINDOW, binge
from renar_backend.badges.streak import last_run, streaks

pytestmark = pytest.mark.property

FIRST = date(2026, 1, 1)
DAYS = st.lists(st.integers(0, 60).map(lambda n: FIRST + timedelta(days=n)), max_size=60)


def _run_ending(day: date, days: set[date]) -> int:
    length = 0
    while day - timedelta(days=length) in days:
        length += 1
    return length


@given(DAYS)
def test_the_run_matches_counting_back_from_each_day(days):
    run, distinct = last_run(days), set(days)
    if not distinct:
        assert run is None
        return
    last = max(distinct)
    assert (run.last_day, run.run_days) == (last, _run_ending(last, distinct))
    assert run.longest == max(_run_ending(day, distinct) for day in distinct)


@given(DAYS, st.integers(0, 5))
def test_a_streak_is_alive_until_the_day_after(days, later):
    current, longest = streaks(days, max(days, default=FIRST) + timedelta(days=later))
    assert current == (_run_ending(max(days), set(days)) if days and later <= 1 else 0)
    assert longest >= current


@given(st.lists(st.tuples(st.integers(0, 72 * 60), st.integers(1, 12)), min_size=1, max_size=40))
def test_the_binge_is_the_fullest_24_hours(taps):
    watches = [seen(ep, watched_at=EVENING + timedelta(minutes=m)) for m, ep in sorted(taps)]
    fullest = max(
        len({w.episode for w in watches if timedelta(0) <= w.watched_at - first.watched_at <= BINGE_WINDOW})
        for first in watches
    )
    (tally,) = binge(watches)
    assert len(tally.reached) == fullest
