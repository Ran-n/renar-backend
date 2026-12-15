#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 04:44:01.844358
Revised: 2026/12/14 04:44:01.844358

The from-scratch watch-minutes total that the Postgres trigger's User.total_watch_minutes
column is checked against. Test-only: request code reads the column, never this.
It restates the rule on purpose (an oracle, not a copy of the trigger): a film counts its
runtime once completed, a show its watched episodes times the episode runtime (every
aired-or-listed episode when completed with none counted), a book nothing, plus the
corrections of each entry.
"""

from collections import defaultdict

from sqlalchemy.orm import Session

from renar_backend.catalog.watch_corrections import corrections_by_item
from renar_backend.constants import DEFAULT_EPISODE_RUNTIME, DEFAULT_FILM_RUNTIME
from renar_backend.models import LibraryEntry, MediaType, WatchStatus


def _runtime_or_default(runtime_minutes: int | None, default: int) -> int:
    """Only None means unknown: an explicit 0 is a real runtime, as the trigger's COALESCE treats it."""
    return default if runtime_minutes is None else runtime_minutes


def item_watch_minutes(item: LibraryEntry) -> int:
    """One entry's watch minutes, by the trigger's rule: a book has none."""
    match item.media_type:
        case MediaType.film:
            done = item.status == WatchStatus.completed
            return _runtime_or_default(item.runtime_minutes, DEFAULT_FILM_RUNTIME) if done else 0
        case MediaType.tv_show:
            eps = item.episodes_watched or 0
            if item.status == WatchStatus.completed and eps == 0 and item.total_episodes:
                eps = item.total_episodes
            return eps * _runtime_or_default(item.runtime_minutes, DEFAULT_EPISODE_RUNTIME)
        case MediaType.book:
            return 0
        case _:
            raise ValueError(f"no watch-time rule for media type {item.media_type!r}")


def total_watch_minutes_by_user(db: Session, user_id: int | None = None) -> dict[int, int]:
    """Total film + tv watch minutes for every user (or one), keyed by user id."""
    totals: dict[int, int] = defaultdict(int)
    query = db.query(LibraryEntry)
    if user_id is not None:
        query = query.filter(LibraryEntry.user_id == user_id)
    corrections = corrections_by_item(db, user_id)
    for item in query.all():
        totals[item.user_id] += item_watch_minutes(item) + corrections.get(item.id, 0)
    return totals
