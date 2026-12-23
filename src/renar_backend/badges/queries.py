#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/23 14:51:51.355513
Revised: 2026/12/23 18:34:39.526338

What the live badges read: a user's tapped watches with their local day, and
the last episode of the shows that have ended.
"""

from collections.abc import Iterable
from dataclasses import dataclass
from datetime import UTC, date, datetime, timedelta

from sqlalchemy import and_, select
from sqlalchemy.dialects.postgresql import distinct_on
from sqlalchemy.orm import Session

from ..constants import ENDED_STATUSES
from ..models import DateOrigin, Episode, LibraryEntry, Title, WatchEvent, utcnow

AIR_WINDOW = timedelta(days=1)
# Renar is younger than this: an earlier or a future tap came from an export imported before 0.32.0, which could
# carry any date. One at the calendar's edge would also leave it when moved to the user's clock.
_FIRST_TAP = datetime(2020, 1, 1, tzinfo=UTC)
_CLOCK_SLACK = timedelta(days=1)


@dataclass(frozen=True)
class MarkedWatch:
    """One watch the user tapped. ``season`` and ``episode`` are None for a
    film or a book, ``air_date`` for an episode without a known one."""

    title_id: int
    season: int | None
    episode: int | None
    watched_at: datetime
    utc_offset_minutes: int | None
    air_date: date | None

    @property
    def local_day(self) -> date:
        """The day on the user's own clock; UTC when the app sent no clock."""
        return (self.watched_at.astimezone(UTC) + timedelta(minutes=self.utc_offset_minutes or 0)).date()

    @property
    def near_airing(self) -> bool:
        """Seen on the air date or the day after: a show that airs in the
        evening in America is seen in Europe the next day."""
        return self.air_date is not None and timedelta(0) <= self.local_day - self.air_date <= AIR_WINDOW


def marked_watches(db: Session, user_id: int) -> list[MarkedWatch]:
    """Every watch the user tapped, rewatches included, oldest first. A typed,
    bulk or imported date never counts for a live badge, nor one that can't be a tap's."""
    episode_of_watch = and_(
        Episode.title_id == LibraryEntry.title_id,
        Episode.season == WatchEvent.season,
        Episode.episode_number == WatchEvent.episode,
    )
    rows = db.execute(
        select(
            LibraryEntry.title_id,
            WatchEvent.season,
            WatchEvent.episode,
            WatchEvent.watched_at,
            WatchEvent.utc_offset_minutes,
            Episode.air_date,
        )
        .join(LibraryEntry, LibraryEntry.id == WatchEvent.media_item_id)
        .outerjoin(Episode, episode_of_watch)
        .where(
            LibraryEntry.user_id == user_id,
            WatchEvent.date_origin == DateOrigin.marked,
            WatchEvent.watched_at.between(_FIRST_TAP, utcnow() + _CLOCK_SLACK),
        )
        .order_by(WatchEvent.watched_at, WatchEvent.id)
    )
    return [MarkedWatch(*row) for row in rows]


def last_episodes(db: Session, title_ids: Iterable[int]) -> set[tuple[int, int, int]]:
    """(title, season, episode) of the last dated episode of each of these
    shows that will not go on."""
    rows = db.execute(
        select(Episode.title_id, Episode.season, Episode.episode_number)
        .join(Title, Title.id == Episode.title_id)
        .where(Title.id.in_(set(title_ids)), Title.show_status.in_(ENDED_STATUSES), Episode.air_date.isnot(None))
        .ext(distinct_on(Episode.title_id))
        .order_by(Episode.title_id, Episode.season.desc(), Episode.episode_number.desc())
    )
    return {tuple(row) for row in rows}
