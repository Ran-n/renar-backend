#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/23 14:54:24.019235
Revised: 2026/12/23 15:00:46.003195

Shared badge test helpers: watches built in memory for the rules, and written
to the database for the paths that read it.
"""

from datetime import UTC, date, datetime, timedelta

from sqlalchemy import select

from renar_backend.badge_models import UserBadge, UserStreak
from renar_backend.badges.queries import MarkedWatch
from renar_backend.database import SessionLocal
from renar_backend.models import DateOrigin, Episode, EpisodeWatch, LibraryEntry, Notification, WatchEvent

AIRED = date(2026, 3, 2)
EVENING = datetime(2026, 3, 2, 21, 0, tzinfo=UTC)


def seen(episode: int | None = 1, **fields) -> MarkedWatch:
    """One tapped watch of season 1 of show 1, on the evening it aired."""
    values = {
        "title_id": 1,
        "season": 1 if episode is not None else None,
        "episode": episode,
        "watched_at": EVENING,
        "utc_offset_minutes": None,
        "air_date": AIRED,
    }
    return MarkedWatch(**(values | fields))


def add_episodes(entry_id: int, *air_dates: date | None, season: int = 1) -> int:
    """Catalog episodes 1..n of the entry's show; the show's title id."""
    with SessionLocal() as db:
        title_id = db.get(LibraryEntry, entry_id).title_id
        db.add_all(
            Episode(title_id=title_id, season=season, episode_number=n, air_date=day)
            for n, day in enumerate(air_dates, 1)
        )
        db.commit()
        return title_id


def write_watch(entry_id: int, episode: int, when: datetime, *, origin: DateOrigin = DateOrigin.marked) -> None:
    """A first watch as the watch routes store it."""
    values = {"media_item_id": entry_id, "season": 1, "episode": episode, "watched_at": when, "date_origin": origin}
    with SessionLocal() as db:
        db.add_all([EpisodeWatch(**values), WatchEvent(**values, is_initial=True)])
        db.commit()


def write_binge(entry_id: int, episodes: int, start: datetime = EVENING) -> None:
    for n in range(1, episodes + 1):
        write_watch(entry_id, n, start + timedelta(minutes=n))


def write_days(entry_id: int, first_day: datetime, days: int) -> None:
    """One tapped episode a day."""
    for n in range(days):
        write_watch(entry_id, n + 1, first_day + timedelta(days=n))


def rows(user_id: int) -> set[tuple[str, int]]:
    """(code, tier) of every badge the user has."""
    with SessionLocal() as db:
        earned = db.execute(select(UserBadge.badge_code, UserBadge.tier).where(UserBadge.user_id == user_id))
        return {tuple(row) for row in earned}


def badge_ids(user_id: int) -> list[int]:
    with SessionLocal() as db:
        return list(db.scalars(select(UserBadge.id).where(UserBadge.user_id == user_id).order_by(UserBadge.id)))


def streak_row(user_id: int) -> tuple[date, int, int] | None:
    with SessionLocal() as db:
        row = db.get(UserStreak, user_id)
        return (row.last_day, row.run_days, row.longest) if row else None


def notices(user_id: int) -> list[tuple[str, str]]:
    """(title, body) of the badge notifications, oldest first."""
    with SessionLocal() as db:
        found = db.execute(
            select(Notification.title, Notification.body)
            .where(Notification.user_id == user_id, Notification.kind == "badge_earned")
            .order_by(Notification.id)
        )
        return [tuple(row) for row in found]
