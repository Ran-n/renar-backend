#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 10:19:36.109794
Revised: 2026/12/20 17:56:48.080616

Item 66: where each watch happened.

A place is stored per watch, not per show, because people change services halfway.
Marking a watch copies the place of the entry's newest watch that has one (see
inherited_place), so a run of episodes on one service takes one edit.
"""

from dataclasses import dataclass, replace

from sqlalchemy import or_
from sqlalchemy.orm import Session

from ..models import EpisodeWatch, LibraryEntry, StreamingProvider, WatchEvent, WatchScreen
from .watch_dates import Scope, WatchMoment, WatchNotFound, episode_watch, newest_film_event


@dataclass(frozen=True)
class Placement:
    """Where a watch happened: the screen and the platform, either or both. Both None clears it."""

    screen: WatchScreen | None = None
    provider_id: int | None = None


class WatchPlaceError(ValueError):
    """A place that can't be stored: an unknown platform."""


def inherited_place(db: Session, item_id: int) -> Placement:
    """The screen and platform of the entry's newest watch that has either; empty when none does."""
    watch = (
        db.query(EpisodeWatch)
        .filter(
            EpisodeWatch.media_item_id == item_id,
            or_(EpisodeWatch.screen.isnot(None), EpisodeWatch.provider_id.isnot(None)),
        )
        .order_by(EpisodeWatch.watched_at.desc(), EpisodeWatch.id.desc())
        .first()
    )
    event = (
        db.query(WatchEvent)
        .filter(
            WatchEvent.media_item_id == item_id,
            or_(WatchEvent.screen.isnot(None), WatchEvent.provider_id.isnot(None)),
        )
        .order_by(WatchEvent.watched_at.desc(), WatchEvent.id.desc())
        .first()
    )
    newest = max((row for row in (watch, event) if row is not None), key=lambda row: row.watched_at, default=None)
    return Placement(newest.screen, newest.provider_id) if newest is not None else Placement()


def with_inherited_place(db: Session, item_id: int, moment: WatchMoment) -> WatchMoment:
    """The moment with the entry's inherited place, unless the moment already names one."""
    if moment.screen is not None or moment.provider_id is not None:
        return moment
    place = inherited_place(db, item_id)
    return replace(moment, screen=place.screen, provider_id=place.provider_id)


def check_service(db: Session, where: Placement) -> None:
    """A platform must be one the server knows."""
    if where.provider_id is not None and db.get(StreamingProvider, where.provider_id) is None:
        raise WatchPlaceError("Unknown streaming service")


def _apply(row: EpisodeWatch | WatchEvent, where: Placement) -> None:
    row.screen = where.screen
    row.provider_id = where.provider_id


def set_episode_place(db: Session, item: LibraryEntry, scope: Scope, *, where: Placement) -> None:
    """The place of an episode's first watch and of its initial event. No commit."""
    check_service(db, where)
    watch = episode_watch(db, item.id, scope)
    if watch is None:
        raise WatchNotFound("Episode not watched")
    _apply(watch, where)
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
    if initial is not None:
        _apply(initial, where)


def set_film_place(db: Session, item: LibraryEntry, *, where: Placement) -> None:
    """The place of a film's newest watch. No commit."""
    check_service(db, where)
    event = newest_film_event(db, item.id)
    if event is None:
        raise WatchNotFound("Film not watched")
    _apply(event, where)


def set_event_place(db: Session, item: LibraryEntry, event_id: int, *, where: Placement) -> None:
    """The place of one watch-through of this entry. No commit."""
    check_service(db, where)
    event = db.query(WatchEvent).filter(WatchEvent.id == event_id, WatchEvent.media_item_id == item.id).first()
    if event is None:
        raise WatchNotFound("Not found")
    _apply(event, where)
