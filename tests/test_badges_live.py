#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/23 14:54:26.023250
Revised: 2026/12/23 15:00:46.740735

The live badge rules at their edges, on watches built in memory: the airing
window, the 24 hours of a binge, premieres, finales and the daily streak.
"""

from datetime import timedelta

import pytest
from _badge_helpers import EVENING, seen

from renar_backend.badges import live

DAY = timedelta(days=1)
HOUR = timedelta(hours=1)


def _count(tallies) -> int:
    (tally,) = tallies
    return len(tally.reached)


@pytest.mark.parametrize(("late", "counts"), [(-DAY, False), (0 * DAY, True), (DAY, True), (2 * DAY, False)], ids=str)
def test_on_air_is_the_air_date_or_the_day_after(late, counts):
    assert bool(live.on_air([seen(watched_at=EVENING + late)])) is counts


def test_the_day_is_the_one_on_the_users_clock():
    late = EVENING + DAY + 2 * HOUR  # 23:00 UTC the day after
    assert seen(watched_at=late).near_airing, "no clock sent: UTC"
    assert not seen(watched_at=late, utc_offset_minutes=120).near_airing, "01:00 two days after in Madrid"


def test_an_episode_without_an_air_date_is_never_on_air():
    assert live.on_air([seen(air_date=None)]) == []


def test_a_rewatch_counts_its_episode_once():
    assert _count(live.on_air([seen(1), seen(1, watched_at=EVENING + HOUR), seen(2)])) == 2


def test_on_air_is_dated_by_the_watch_that_reached_it():
    (tally,) = live.on_air([seen(n, watched_at=EVENING + n * HOUR / 10) for n in range(1, 6)])
    assert tally.reached[4] == EVENING + HOUR / 2


def test_each_show_has_its_own_tally():
    assert {t.title_id for t in live.on_air([seen(title_id=1), seen(title_id=2)])} == {1, 2}


def test_a_binge_fits_in_24_hours():
    exact = [seen(n, watched_at=EVENING + n * 6 * HOUR) for n in range(5)]
    assert _count(live.binge(exact)) == 5, "the first and the fifth are exactly 24 hours apart"
    spread = [seen(n, watched_at=EVENING + n * 6.25 * HOUR) for n in range(5)]
    assert _count(live.binge(spread)) == 4


def test_a_binge_needs_different_episodes_and_ignores_films():
    again = [seen(1, watched_at=EVENING + n * HOUR) for n in range(5)]
    assert _count(live.binge(again)) == 1
    assert live.binge([seen(None)]) == []


def test_premieres_are_first_episodes_of_real_seasons():
    watches = [seen(1), seen(1, season=2), seen(2, title_id=2), seen(1, title_id=3, season=0), seen(1, title_id=4)]
    assert _count(live.premiere_night(watches)) == 2, "shows 1 and 4"
    assert _count(live.premiere_night([seen(1, watched_at=EVENING + 2 * DAY)])) == 0


def test_a_finale_is_the_last_episode_of_an_ended_show():
    last = {(1, 1, 8)}
    assert _count(live.finale([seen(8)], last)) == 1
    assert _count(live.finale([seen(7)], last)) == 0
    assert _count(live.finale([seen(8, watched_at=EVENING + 2 * DAY)], last)) == 0


def test_the_streak_counts_days_and_a_gap_starts_again():
    days = [0, 1, 2, 4, 5]
    (tally,) = live.daily_streak([seen(watched_at=EVENING + d * DAY) for d in days])
    assert tally.reached == tuple(EVENING + d * DAY for d in (0, 1, 2))


def test_a_film_and_a_second_watch_of_the_day_keep_one_day():
    watches = [seen(None), seen(1, watched_at=EVENING + HOUR), seen(None, watched_at=EVENING + DAY)]
    assert _count(live.daily_streak(watches)) == 2
