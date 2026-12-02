#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 10:19:36.109794
Revised: 2026/12/01 10:28:39.649397

Item 66: where each watch happened.

A place is stored per watch, not per show, because people change services halfway.
Marking a watch copies the place of the entry's newest watch that has one (see
inherited_place), so a run of episodes on one service takes one edit.
"""

from dataclasses import replace

from sqlalchemy.orm import Session

from ..models import EpisodeWatch, LibraryEntry, StreamingProvider, WatchEvent, WatchPlace
from .watch_dates import Scope, WatchMoment, WatchNotFound, episode_watch, newest_film_event


class WatchPlaceError(ValueError):
    """A place that can't be stored: an unknown streaming service."""


def inherited_place(db: Session, item_id: int) -> tuple[WatchPlace | None, int | None]:
    """The place and service of the entry's newest watch that has a place; (None, None) when none does."""
    watch = (
        db.query(EpisodeWatch)
        .filter(EpisodeWatch.media_item_id == item_id, EpisodeWatch.place.isnot(None))
        .order_by(EpisodeWatch.watched_at.desc(), EpisodeWatch.id.desc())
        .first()
    )
    event = (
        db.query(WatchEvent)
        .filter(WatchEvent.media_item_id == item_id, WatchEvent.place.isnot(None))
        .order_by(WatchEvent.watched_at.desc(), WatchEvent.id.desc())
        .first()
    )
    newest = max((row for row in (watch, event) if row is not None), key=lambda row: row.watched_at, default=None)
    return (newest.place, newest.provider_id) if newest is not None else (None, None)


def with_inherited_place(db: Session, item_id: int, moment: WatchMoment) -> WatchMoment:
    """The moment with the entry's inherited place, unless the moment already names one."""
    if moment.place is not None:
        return moment
    place, provider_id = inherited_place(db, item_id)
    return replace(moment, place=place, provider_id=provider_id)


def check_service(db: Session, place: WatchPlace | None, provider_id: int | None) -> None:
    """A streaming place must name a service the server knows."""
    if place == WatchPlace.streaming and db.get(StreamingProvider, provider_id) is None:
        raise WatchPlaceError("Unknown streaming service")


def _apply(row, place: WatchPlace | None, provider_id: int | None) -> None:
    row.place = place
    row.provider_id = provider_id


def set_episode_place(
    db: Session, item: LibraryEntry, season: int, episode: int, place: WatchPlace | None, provider_id: int | None
) -> None:
    """The place of an episode's first watch and of its initial event. No commit."""
    check_service(db, place, provider_id)
    watch = episode_watch(db, item.id, Scope(season, episode))
    if watch is None:
        raise WatchNotFound("Episode not watched")
    _apply(watch, place, provider_id)
    initial = (
        db.query(WatchEvent)
        .filter(
            WatchEvent.media_item_id == item.id,
            WatchEvent.season == season,
            WatchEvent.episode == episode,
            WatchEvent.is_initial.is_(True),
        )
        .first()
    )
    if initial is not None:
        _apply(initial, place, provider_id)


def set_film_place(db: Session, item: LibraryEntry, place: WatchPlace | None, provider_id: int | None) -> None:
    """The place of a film's newest watch. No commit."""
    check_service(db, place, provider_id)
    event = newest_film_event(db, item.id)
    if event is None:
        raise WatchNotFound("Film not watched")
    _apply(event, place, provider_id)


def set_event_place(
    db: Session, item: LibraryEntry, event_id: int, place: WatchPlace | None, provider_id: int | None
) -> None:
    """The place of one watch-through of this entry. No commit."""
    check_service(db, place, provider_id)
    event = db.query(WatchEvent).filter(WatchEvent.id == event_id, WatchEvent.media_item_id == item.id).first()
    if event is None:
        raise WatchNotFound("Not found")
    _apply(event, place, provider_id)
