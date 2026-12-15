#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/23 08:13:13.022305
Revised: 2026/12/14 18:47:03.099405

Home's "Watch Next" list (`GET /media?status_filter=watching&order_by=last_watched`):
which in-progress entries it shows, in what order, and keeping the
`last_watched_at` it orders by true to the user's real watch history.

Order: #1 is what the user watched last. Then the shows they've started
that have a new episode (an unwatched one that aired after their last
watch of that show), newest air date first. Then everything else by last
watch, newest first, and last the entries never watched (imported as
"watching" but never started: none of their episodes is news). Ties break
on the newest entry, so the order never depends on how the database
happens to return equal rows.

A tv_show caught up on everything aired after its position (its highest
watched episode) is left out until a new episode airs; an unwatched episode
behind the position (a skipped earlier season) doesn't count. That's
checked live against `episodes`/`episode_watches`, not the stored `status`,
which only changes on a write and goes stale as soon as an episode airs
with the user doing nothing.
"""

from datetime import UTC, datetime

from sqlalchemy import Date, and_, cast, exists, func, or_, select, tuple_, update
from sqlalchemy.orm import Session

from ..models import Episode, EpisodeWatch, LibraryEntry, MediaType, Title, WatchEvent, WatchStatus, utc_today
from .progress import SPECIALS_SEASON

# a timestamp older than any real watch, so GREATEST/comparisons never see NULL
_NEVER = datetime(1970, 1, 1, tzinfo=UTC)


def _unwatched_aired_conditions() -> list:
    """Conditions on `Episode`, correlated to the outer `LibraryEntry` row:
    the episode has aired and this entry has no `EpisodeWatch` for it.

    The inner EXISTS sits two query levels below the `LibraryEntry` it must
    match. SQLAlchemy only auto-correlates one level, so without
    `.correlate(LibraryEntry, Episode)` it silently read `media_items` as a
    fresh, uncorrelated table: "has *any* entry watched this season/episode
    number", which matched almost everywhere and hid nearly every show."""
    return [
        Episode.title_id == LibraryEntry.title_id,
        Episode.season > SPECIALS_SEASON,  # specials don't count, as in progress.py
        Episode.air_date.isnot(None),
        Episode.air_date <= utc_today(),
        _after_position(),
        ~exists()
        .where(
            EpisodeWatch.media_item_id == LibraryEntry.id,
            EpisodeWatch.season == Episode.season,
            EpisodeWatch.episode == Episode.episode_number,
        )
        .correlate(LibraryEntry, Episode),
    ]


def _after_position():
    """The episode comes after the entry's position (its highest watched
    episode), or the entry has none. An episode behind it is a gap the user
    skipped, such as the earlier seasons of a show followed from season 17:
    it is never "next", so it must not keep a caught-up show on Home, where
    the card would offer the next episode, one that hasn't aired."""
    return or_(
        LibraryEntry.current_season.is_(None),
        LibraryEntry.current_episode.is_(None),
        tuple_(Episode.season, Episode.episode_number)
        > tuple_(LibraryEntry.current_season, LibraryEntry.current_episode),
    )


def has_unwatched_aired_episode():
    """EXISTS: this entry has an aired episode it hasn't watched."""
    return exists().where(and_(*_unwatched_aired_conditions()))


def has_known_aired_episode():
    """EXISTS: at least one aired episode is synced for this title. Without
    it, a show with no episode data yet (season list never pulled, brand-new
    addition) would look exactly like a caught-up one and vanish."""
    return exists().where(
        Episode.title_id == LibraryEntry.title_id,
        Episode.season > SPECIALS_SEASON,
        Episode.air_date.isnot(None),
        Episode.air_date <= utc_today(),
    )


def watch_next_filter():
    """Keep films and books (a book being read is "up next" like an unfinished
    show, item 74), shows with no episode data yet, and shows with something
    aired left to watch. Films and books short-circuit before the correlated EXISTS."""
    return or_(Title.media_type != MediaType.tv_show, ~has_known_aired_episode(), has_unwatched_aired_episode())


def newest_new_episode_aired():
    """Scalar: air date of this entry's newest unwatched episode that aired
    after its last watch, or NULL. NULL for an entry never watched, since
    every episode of a show never started isn't "new"."""
    return (
        select(func.max(Episode.air_date))
        .where(
            *_unwatched_aired_conditions(),
            LibraryEntry.last_watched_at.isnot(None),
            Episode.air_date > cast(LibraryEntry.last_watched_at, Date),
        )
        .correlate(LibraryEntry)
        .scalar_subquery()
    )


def watch_next_order() -> tuple:
    """ORDER BY clauses for the recency part: last watch first, never-watched
    last, newest entry first on ties. The page's ranking in watch_next_page (this module)
    puts the first of these first and the new episodes after it."""
    return LibraryEntry.last_watched_at.desc().nullslast(), LibraryEntry.id.desc()


def restamp_last_watched(db: Session, user_id: int) -> int:
    """Set each of the user's in-progress or finished entries'
    `last_watched_at` to its latest real watch (episode or watch event), when
    that is newer than what it has. Imports write watch history with its real
    dates but never touched this column, so every imported show sorted as
    "never watched". Never moves a stamp backwards: a newer stamp from a
    status change made in the app stays. Returns the rows changed; the caller
    commits."""
    latest_episode = (
        select(func.max(EpisodeWatch.watched_at)).where(EpisodeWatch.media_item_id == LibraryEntry.id).scalar_subquery()
    )
    latest_event = (
        select(func.max(WatchEvent.watched_at)).where(WatchEvent.media_item_id == LibraryEntry.id).scalar_subquery()
    )
    latest = func.greatest(latest_episode, latest_event)
    result = db.execute(
        update(LibraryEntry)
        .where(
            LibraryEntry.user_id == user_id,
            LibraryEntry.status.in_((WatchStatus.watching, WatchStatus.completed)),
            latest > func.coalesce(LibraryEntry.last_watched_at, _NEVER),
        )
        .values(last_watched_at=latest)
        .execution_options(synchronize_session=False)
    )
    return result.rowcount


def watch_next_page(query, offset: int, limit: int) -> list[LibraryEntry]:
    """One page of Home's Watch Next, ranked in SQL over the whole list so pages never
    overlap: #1 is the last watch, then the new episodes by air date, then the rest by
    last watch (the order catalog/watch_next.py defines). Only the page's ids and its
    entries leave the database."""
    db = query.session
    newest = newest_new_episode_aired()
    position = func.row_number().over(order_by=list(watch_next_order())).label("position")
    ranked = (
        query.filter(watch_next_filter())
        .with_entities(LibraryEntry.id.label("id"), newest.label("newest"), position)
        .order_by(None)
        .subquery()
    )
    order = (ranked.c.position != 1, ranked.c.newest.is_(None), ranked.c.newest.desc().nulls_last(), ranked.c.position)
    ids = [entry_id for (entry_id,) in db.query(ranked.c.id).order_by(*order).offset(offset).limit(limit)]
    by_id = {entry.id: entry for entry in query.filter(LibraryEntry.id.in_(ids)).all()}
    # an id ranked a moment ago may have changed status or been deleted since: it is left off the page
    return [by_id[entry_id] for entry_id in ids if entry_id in by_id]
