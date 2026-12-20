#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 09:11:06.162695
Revised: 2026/12/20 17:56:47.755276

Watch dates and the rating cache that follows them (item 60).

A watch's date can be given or corrected, so the newest watch decides two
things: `LibraryEntry.last_watched_at` (Home's order) and which rewatch's
grade the cache column shows. Both are recomputed here from the rows, not
set to "now", so an unmark or a grade never moves a show on Home.

Route code turns `WatchDateError` into a 422 and `WatchNotFound` into a 404.
"""

import logging
from dataclasses import dataclass
from datetime import UTC, datetime, timedelta

from sqlalchemy import func
from sqlalchemy.orm import Session

from ..models import DateOrigin, EpisodeWatch, LibraryEntry, MediaType, WatchEvent, WatchScreen, utcnow

_log = logging.getLogger(__name__)

# Phone clocks drift: a date a few minutes ahead of the server is accepted.
FUTURE_TOLERANCE = timedelta(minutes=5)
EARLIEST_WATCH = datetime(1900, 1, 1, tzinfo=UTC)


class WatchDateError(ValueError):
    """A watch date that can't be saved. The message is the 422 detail."""


class WatchNotFound(LookupError):
    """There is no watch to change (404)."""


@dataclass(frozen=True)
class Scope:
    """Which watch-through a watch belongs to: the whole item (both None) or
    one episode (season and episode set)."""

    season: int | None
    episode: int | None


ITEM_SCOPE = Scope(None, None)


@dataclass(frozen=True)
class WatchMoment:
    """When a watch happened, and the caller's clock at that moment: the
    offset from UTC in minutes, None when the caller didn't say. Every watch
    row a request makes takes its moment from one of these."""

    watched_at: datetime
    utc_offset_minutes: int | None = None
    origin: DateOrigin = DateOrigin.marked
    # Where the watch happened (item 66): copied from the entry's newest watch with a place when
    # a watch is made, so None here means "inherit" for a new row and "not said" for an import.
    screen: WatchScreen | None = None
    provider_id: int | None = None


def check_moment(moment: WatchMoment, now: datetime) -> None:
    """Refuse a date that can't be a watch: no time zone, before 1900, or more
    than FUTURE_TOLERANCE ahead of the server. Air dates don't matter here: a
    premiere can be watched before it airs."""
    if moment.watched_at.tzinfo is None:
        raise WatchDateError("watched_at needs a time zone")
    if moment.watched_at < EARLIEST_WATCH:
        raise WatchDateError("watched_at is before 1900")
    if moment.watched_at > now + FUTURE_TOLERANCE:
        raise WatchDateError("watched_at is more than 5 minutes ahead of the server")


def latest_event(db: Session, item_id: int, scope: Scope) -> WatchEvent | None:
    """The newest WatchEvent of `scope`: the watch-through whose rating the
    cache column mirrors."""
    return (
        db.query(WatchEvent)
        .filter(
            WatchEvent.media_item_id == item_id,
            WatchEvent.season == scope.season,
            WatchEvent.episode == scope.episode,
        )
        .order_by(WatchEvent.watched_at.desc(), WatchEvent.id.desc())
        .first()
    )


def latest_rewatch(db: Session, item_id: int, scope: Scope) -> WatchEvent | None:
    """The newest rewatch of `scope`: its newest WatchEvent that is not the
    first watch. The rows _rewatches counts, so an undo removes only a rewatch."""
    return (
        db.query(WatchEvent)
        .filter(
            WatchEvent.media_item_id == item_id,
            WatchEvent.season == scope.season,
            WatchEvent.episode == scope.episode,
            WatchEvent.is_initial.is_not(True),
        )
        .order_by(WatchEvent.watched_at.desc(), WatchEvent.id.desc())
        .first()
    )


def episode_watch(db: Session, item_id: int, scope: Scope) -> EpisodeWatch | None:
    return (
        db.query(EpisodeWatch)
        .filter(
            EpisodeWatch.media_item_id == item_id,
            EpisodeWatch.season == scope.season,
            EpisodeWatch.episode == scope.episode,
        )
        .first()
    )


def cache_rating(db: Session, item: LibraryEntry, scope: Scope) -> int | None:
    """The denormalized rating the triggers read for `scope`: LibraryEntry's
    for the whole item, EpisodeWatch's for one episode (None without that row)."""
    if scope.season is None:
        return item.rating
    watch = episode_watch(db, item.id, scope)
    return watch.rating if watch is not None else None


def mirror_cache_rating(db: Session, item: LibraryEntry, scope: Scope, *, rating: int | None) -> None:
    """Write `rating` to the denormalized cache column for `scope`, which the
    trigger-maintained community aggregate reads."""
    if scope.season is None:
        item.rating = rating
        return
    watch = episode_watch(db, item.id, scope)
    if watch is not None:
        watch.rating = rating


def sync_rating_cache(db: Session, item: LibraryEntry, season: int | None, *, episode: int | None) -> None:
    """Copy the grade of the scope's newest watch to the cache column (None
    when no watch is left). Call after a watch was removed or re-dated."""
    db.flush()
    newest = latest_event(db, item.id, Scope(season, episode))
    mirror_cache_rating(db, item, Scope(season, episode), rating=newest.rating if newest is not None else None)


def newest_watch_at(db: Session, item_id: int) -> datetime | None:
    """The date of the entry's newest watch, episode or whole-item."""
    episode = db.query(func.max(EpisodeWatch.watched_at)).filter(EpisodeWatch.media_item_id == item_id).scalar()
    event = db.query(func.max(WatchEvent.watched_at)).filter(WatchEvent.media_item_id == item_id).scalar()
    dates = [when for when in (episode, event) if when is not None]
    return max(dates) if dates else None


def refresh_last_watched(db: Session, item: LibraryEntry) -> None:
    """Set `last_watched_at` to the newest watch of the entry. An entry with no
    watch at all (a show started by hand) keeps its stamp. No commit."""
    db.flush()
    newest = newest_watch_at(db, item.id)
    if newest is not None:
        item.last_watched_at = newest


def reset_last_watched(db: Session, item: LibraryEntry) -> None:
    """Set `last_watched_at` to the newest watch that is left, None when no watch is left. Call after a
    watch was removed: a diary date must not keep a watch that no longer exists. A show whose progress
    was typed in by hand (episodes counted, no episode rows) keeps its stamp: it dates that progress,
    not a removed watch. No commit."""
    db.flush()
    newest = newest_watch_at(db, item.id)
    if newest is None and item.media_type == MediaType.tv_show and item.episodes_watched:
        return
    item.last_watched_at = newest


def _rewatches(db: Session, item_id: int, scope: Scope) -> list[WatchEvent]:
    """The scope's rewatches: every event but the initial one."""
    return (
        db.query(WatchEvent)
        .filter(
            WatchEvent.media_item_id == item_id,
            WatchEvent.season == scope.season,
            WatchEvent.episode == scope.episode,
            WatchEvent.is_initial.is_not(True),
        )
        .all()
    )


def _first_watch_date(db: Session, item_id: int, scope: Scope) -> datetime | None:
    """When the scope was first watched: its initial event, else its episode row."""
    initial = (
        db.query(WatchEvent)
        .filter(
            WatchEvent.media_item_id == item_id,
            WatchEvent.season == scope.season,
            WatchEvent.episode == scope.episode,
            WatchEvent.is_initial.is_(True),
        )
        .first()
    )
    if initial is not None:
        return initial.watched_at
    if scope.season is None:
        return None
    watch = episode_watch(db, item_id, scope)
    return watch.watched_at if watch is not None else None


def check_rewatch_date(db: Session, item_id: int, scope: Scope, *, when: datetime) -> None:
    """A rewatch can't be before its first watch."""
    first = _first_watch_date(db, item_id, scope)
    if first is not None and when < first:
        raise WatchDateError("a rewatch can't be before its first watch")


def _check_first_date(db: Session, item_id: int, scope: Scope, *, when: datetime) -> None:
    """A first watch can't be later than one of its rewatches."""
    for rewatch in _rewatches(db, item_id, scope):
        if rewatch.watched_at < when:
            raise WatchDateError("a first watch can't be later than one of its rewatches")


def _apply(row, moment: WatchMoment) -> None:
    row.watched_at = moment.watched_at
    row.utc_offset_minutes = moment.utc_offset_minutes
    row.date_origin = moment.origin


def set_first_watch(db: Session, item: LibraryEntry, scope: Scope, *, moment: WatchMoment) -> None:
    """Date the first watch of one episode: its EpisodeWatch and, when it has
    one, its initial WatchEvent. No commit."""
    watch = episode_watch(db, item.id, scope)
    if watch is None:
        raise WatchNotFound("Episode not watched")
    check_moment(moment, utcnow())
    initial = (
        db.query(WatchEvent)
        .filter(
            WatchEvent.media_item_id == item.id,
            WatchEvent.season == scope.season,
            WatchEvent.episode == scope.episode,
            WatchEvent.is_initial.is_(True),
        )
        .first()
    )
    _check_first_date(db, item.id, scope, when=moment.watched_at)
    _apply(watch, moment)
    if initial is not None:
        _apply(initial, moment)
    refresh_last_watched(db, item)
    sync_rating_cache(db, item, scope.season, episode=scope.episode)


def set_event_date(db: Session, item: LibraryEntry, event: WatchEvent, *, moment: WatchMoment) -> None:
    """Date one watch event. An initial event also dates its episode row.
    No commit."""
    check_moment(moment, utcnow())
    scope = Scope(event.season, event.episode)
    if event.is_initial:
        _check_first_date(db, item.id, scope, when=moment.watched_at)
        if scope.season is not None:
            watch = episode_watch(db, item.id, scope)
            if watch is not None:
                _apply(watch, moment)
    else:
        check_rewatch_date(db, item.id, scope, when=moment.watched_at)
    _apply(event, moment)
    refresh_last_watched(db, item)
    sync_rating_cache(db, item, event.season, episode=event.episode)


def newest_film_event(db: Session, item_id: int) -> WatchEvent | None:
    return (
        db.query(WatchEvent)
        .filter(WatchEvent.media_item_id == item_id, WatchEvent.season.is_(None), WatchEvent.episode.is_(None))
        .order_by(WatchEvent.watched_at.desc(), WatchEvent.id.desc())
        .first()
    )
