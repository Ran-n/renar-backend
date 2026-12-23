#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/23 14:51:49.578710
Revised: 2026/12/23 15:00:48.761129

The rules of the live badges: On air, Binge, Premiere night, Finale and the
daily streak. Each turns the user's tapped watches into tallies: for a badge
and its subject, the moment each further step was reached. A tally gives both
the tiers earned with their dates and how close the next one is.

Pure, apart from ``live_tallies``, which reads the watches once for all five.
"""

from collections import defaultdict, deque
from collections.abc import Callable, Hashable, Iterable
from dataclasses import dataclass
from datetime import datetime, timedelta

from sqlalchemy.orm import Session

from . import streak
from .catalog import BINGE, DAILY_STREAK, FINALE, ON_AIR, PREMIERE_NIGHT, Badge
from .queries import MarkedWatch, last_episodes, marked_watches

BINGE_WINDOW = timedelta(hours=24)


@dataclass(frozen=True)
class Tally:
    """``reached[n - 1]`` is when the count for ``badge`` first got to n."""

    badge: Badge
    title_id: int | None
    reached: tuple[datetime, ...]


def _first_moments(watches: Iterable[MarkedWatch], key: Callable[[MarkedWatch], Hashable]) -> tuple[datetime, ...]:
    """When each distinct ``key`` was first seen. ``watches`` come oldest first."""
    firsts: dict[Hashable, datetime] = {}
    for watch in watches:
        firsts.setdefault(key(watch), watch.watched_at)
    return tuple(firsts.values())


def _by_show(watches: Iterable[MarkedWatch]) -> dict[int, list[MarkedWatch]]:
    shows: dict[int, list[MarkedWatch]] = defaultdict(list)
    for watch in watches:
        if watch.episode is not None:
            shows[watch.title_id].append(watch)
    return shows


def _episode(watch: MarkedWatch) -> Hashable:
    return watch.season, watch.episode


def on_air(watches: list[MarkedWatch]) -> list[Tally]:
    """Per show: its episodes seen within a day of airing."""
    live = _by_show(w for w in watches if w.near_airing)
    return [Tally(ON_AIR, title_id, _first_moments(seen, _episode)) for title_id, seen in live.items()]


def binge(watches: list[MarkedWatch]) -> list[Tally]:
    """Per show: the most episodes seen inside any 24 hours."""
    return [Tally(BINGE, title_id, _binge_steps(seen)) for title_id, seen in _by_show(watches).items()]


def _binge_steps(seen: list[MarkedWatch]) -> tuple[datetime, ...]:
    window: deque[MarkedWatch] = deque()
    steps: list[datetime] = []
    for watch in seen:
        window.append(watch)
        while watch.watched_at - window[0].watched_at > BINGE_WINDOW:
            window.popleft()
        if len({_episode(w) for w in window}) > len(steps):
            steps.append(watch.watched_at)
    return tuple(steps)


def premiere_night(watches: list[MarkedWatch]) -> list[Tally]:
    """The shows with a season's first episode seen within a day of airing.
    Season 0 holds the specials, which have no premiere."""
    premieres = [w for w in watches if w.near_airing and w.episode == 1 and w.season]
    return [Tally(PREMIERE_NIGHT, None, _first_moments(premieres, lambda w: w.title_id))]


def finale(watches: list[MarkedWatch], last: set[tuple[int, int, int]]) -> list[Tally]:
    """The ended shows whose last episode was seen within a day of airing."""
    finales = [w for w in watches if w.near_airing and (w.title_id, w.season, w.episode) in last]
    return [Tally(FINALE, None, _first_moments(finales, lambda w: w.title_id))]


def daily_streak(watches: list[MarkedWatch]) -> list[Tally]:
    """The longest run of local days with a watch, by the first watch of each day."""
    first_of_day: dict = {}
    for watch in watches:
        first_of_day.setdefault(watch.local_day, watch.watched_at)
    steps: list[datetime] = []
    for day, length in streak.run_lengths(first_of_day):
        if length > len(steps):
            steps.append(first_of_day[day])
    return [Tally(DAILY_STREAK, None, tuple(steps))]


def live_tallies(db: Session, watches: list[MarkedWatch]) -> list[Tally]:
    """Every live badge's tallies for one user's watches."""
    candidates = {w.title_id for w in watches if w.near_airing}
    last = last_episodes(db, candidates)
    return [
        *on_air(watches),
        *binge(watches),
        *premiere_night(watches),
        *finale(watches, last),
        *daily_streak(watches),
    ]


def user_tallies(db: Session, user_id: int) -> list[Tally]:
    return live_tallies(db, marked_watches(db, user_id))
