#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/09 15:59:25.836736
Revised: 2026/12/01 10:28:23.202809

Watch-status rules shared by every path that recomputes a library entry's
progress: per-episode toggles, imports, and a show's production status
changing on a TMDB refresh.

A still-airing show the user is up to date on stays "watching" (In
progress), never "completed" — "completed" means there's nothing left to
watch, which isn't true while new episodes keep coming. Only a show that
has ended (or a film) can be completed.
"""

import logging
from collections.abc import Iterable
from datetime import date

from sqlalchemy import func
from sqlalchemy.orm import Session

from ..constants import ENDED_STATUSES
from ..models import Episode, EpisodeWatch, LibraryEntry, MediaType, Title, WatchStatus

_log = logging.getLogger(__name__)

# TMDB's and TVDB's season for specials. They are watched and counted like
# any episode, but finishing a show doesn't take them and they can't stand
# in for a regular episode: no episode total includes them.
SPECIALS_SEASON = 0


def show_is_airing(title: Title | None) -> bool:
    """True for a tv_show whose TMDB production status is known and not
    ended. An unknown status (unmatched title, not fetched yet) counts as
    not airing, so completion keeps working for shows with no TMDB data."""
    return bool(
        title is not None
        and title.media_type == MediaType.tv_show
        and title.show_status
        and title.show_status not in ENDED_STATUSES
    )


def caught_up_status(item: LibraryEntry) -> WatchStatus:
    """The status for an entry whose every aired episode is watched."""
    return WatchStatus.watching if show_is_airing(item.title_ref) else WatchStatus.completed


def regular_episode_count(watches: Iterable[EpisodeWatch]) -> int:
    """How many of `watches` count toward finishing the show (no specials)."""
    return sum(1 for watch in watches if watch.season > SPECIALS_SEASON)


def _regular_episodes_watched(item: LibraryEntry, db: Session) -> int:
    """`item.episodes_watched` without the specials among its watch rows; an
    entry with none (progress typed in by hand) is taken as it is."""
    specials = (
        db.query(func.count(EpisodeWatch.id))
        .filter(EpisodeWatch.media_item_id == item.id, EpisodeWatch.season <= SPECIALS_SEASON)
        .scalar()
    )
    return item.episodes_watched - specials


def aired_episode_total(title_id: int, db: Session) -> int | None:
    """How many regular episodes have actually aired, per the synced Episode
    catalog — None when nothing's synced yet for this title (callers fall
    back to the flat Title.total_episodes count).

    Title.total_episodes comes straight from TMDB's number_of_episodes,
    which can already include an announced episode that hasn't aired."""
    known = db.query(func.count(Episode.id)).filter(Episode.title_id == title_id, Episode.season > SPECIALS_SEASON)
    if not known.scalar():
        return None
    return known.filter(Episode.air_date.isnot(None), Episode.air_date <= date.today()).scalar()


def completed_seasons(db: Session, item: LibraryEntry, season: int | None = None) -> list[int]:
    """The seasons of `item`'s show the owner has fully watched, ascending:
    every episode of the season that has aired, per the synced Episode
    catalog, has a watch row. `season` limits the check to that one season.

    A season the catalog knows no aired episode of is never complete: with
    nothing to compare against there is no telling the last watched episode
    was the last one. An unaired or undated episode doesn't hold a season
    back, so a season still airing is complete while the owner is caught up
    and stops being so when its next episode airs."""
    aired = db.query(Episode.season, Episode.episode_number).filter(
        Episode.title_id == item.title_id, Episode.air_date.isnot(None), Episode.air_date <= date.today()
    )
    watched = db.query(EpisodeWatch.season, EpisodeWatch.episode).filter(EpisodeWatch.media_item_id == item.id)
    if season is not None:
        aired = aired.filter(Episode.season == season)
        watched = watched.filter(EpisodeWatch.season == season)
    aired_by_season: dict[int, set[int]] = {}
    for s, number in aired:
        aired_by_season.setdefault(s, set()).add(number)
    watched_by_season: dict[int, set[int]] = {}
    for s, number in watched:
        watched_by_season.setdefault(s, set()).add(number)
    return sorted(s for s, numbers in aired_by_season.items() if numbers <= watched_by_season.get(s, set()))


def season_is_complete(db: Session, item: LibraryEntry, season: int) -> bool:
    """Whether the owner has watched every aired episode of `season`."""
    return bool(completed_seasons(db, item, season))


def resolve_status(item: LibraryEntry, db: Session) -> None:
    """Recompute `item.status` from `item.episodes_watched` (the caller keeps
    that counter current). No commit."""
    apply_status(item, db, aired_episode_total(item.title_id, db))


def apply_status(item: LibraryEntry, db: Session, aired: int | None) -> None:
    """resolve_status with the title's aired-episode total (aired_episode_total)
    already known: a caller resolving many entries of one title computes it
    once. None falls back to the flat Title.total_episodes count."""
    total = aired if aired is not None else item.total_episodes
    if total and _regular_episodes_watched(item, db) >= total:
        item.status = _caught_up_status(item)
    elif total and item.status == WatchStatus.completed:
        # no longer every episode is watched — undo the auto-promotion.
        # Guarded on `total`: a film has no episode concept (`total` None),
        # so a completed film is never demoted here.
        item.status = WatchStatus.watching if item.episodes_watched > 0 else WatchStatus.want_to_watch
    elif item.episodes_watched > 0 and item.status == WatchStatus.want_to_watch:
        item.status = WatchStatus.watching


def _caught_up_status(item: LibraryEntry) -> WatchStatus:
    """The status of an entry that has watched every aired episode: an ended
    show is completed; an airing one is in progress, not finished."""
    if not show_is_airing(item.title_ref):
        return WatchStatus.completed
    if item.status in (WatchStatus.completed, WatchStatus.want_to_watch):
        return WatchStatus.watching
    return item.status


def refresh_title_entries(db: Session, title: Title) -> None:
    """Re-resolve every in-progress/completed entry of `title` after its
    show_status changed: an ended show the user is caught up on becomes
    completed, a revived one goes back to watching. No commit."""
    entries = (
        db.query(LibraryEntry)
        .filter(
            LibraryEntry.title_id == title.id,
            LibraryEntry.status.in_((WatchStatus.watching, WatchStatus.completed)),
        )
        .all()
    )
    aired = aired_episode_total(title.id, db)  # one catalog count for the title, not one per entry
    for entry in entries:
        before = entry.status
        apply_status(entry, db, aired)
        if entry.status != before:
            _log.info(
                "entry %s of title %s: %s -> %s after show_status changed to %r",
                entry.id,
                title.id,
                before.value,
                entry.status.value,
                title.show_status,
            )
