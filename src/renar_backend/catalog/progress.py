#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/09 15:59:25.836736
Revised: 2026/12/26 18:42:28.121071

Watch-status rules shared by every path that recomputes a library entry's
progress: per-episode toggles, imports, and a show's production status
changing on a TMDB refresh.

A still-airing show the user is up to date on stays "watching" (In
progress), never "completed" — "completed" means there's nothing left to
watch, which isn't true while new episodes keep coming. Only a show that
has ended (or a film) can be completed.
"""

import logging
from collections.abc import Collection, Iterable
from typing import NamedTuple

from sqlalchemy import ColumnElement, Select, exists, func, select
from sqlalchemy.orm import Session

from ..constants import ENDED_STATUSES
from ..models import Episode, EpisodeWatch, LibraryEntry, MediaType, Title, WatchStatus, utc_today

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
    """The status of an entry whose every aired episode is watched: an ended
    show is completed; an airing one is in progress, not finished. A status
    the caller set itself (paused, dropped) stays on an airing show. The
    importers call this only for entries that are neither, so they get
    "watching" as before."""
    if not show_is_airing(item.title_ref):
        return WatchStatus.completed
    if item.status in (WatchStatus.completed, WatchStatus.want_to_watch):
        return WatchStatus.watching
    return item.status


def regular_episode_count(watches: Iterable[EpisodeWatch]) -> int:
    """How many of `watches` count toward finishing the show (no specials)."""
    return sum(1 for watch in watches if watch.season > SPECIALS_SEASON)


def _specials_counts(entry_ids: Collection[int] | Select) -> Select:
    """(entry id, how many of its watch rows are specials); no row for an entry with none."""
    return (
        select(EpisodeWatch.media_item_id, func.count(EpisodeWatch.id).label("specials"))
        .where(EpisodeWatch.media_item_id.in_(entry_ids), EpisodeWatch.season <= SPECIALS_SEASON)
        .group_by(EpisodeWatch.media_item_id)
    )


def _aired_counts(title_ids: Collection[int] | Select) -> Select:
    """(title id, how many of its regular episodes have aired); no row for a
    title none is known of. An undated episode counts as not aired."""
    return (
        select(Episode.title_id, func.count(Episode.id).filter(Episode.air_date <= utc_today()).label("aired"))
        .where(Episode.title_id.in_(title_ids), Episode.season > SPECIALS_SEASON)
        .group_by(Episode.title_id)
    )


def specials_watched(db: Session, entry_ids: list[int]) -> dict[int, int]:
    """Entry id -> how many of its watch rows are specials, for all the entries
    in one query. An entry with no specials is absent (count 0)."""
    if not entry_ids:
        return {}
    return {entry_id: specials for entry_id, specials in db.execute(_specials_counts(entry_ids))}


def aired_episode_total(title_id: int, db: Session) -> int | None:
    """How many regular episodes have actually aired, per the synced Episode
    catalog — None when nothing's synced yet for this title (callers fall
    back to the flat Title.total_episodes count).

    Title.total_episodes comes straight from TMDB's number_of_episodes,
    which can already include an announced episode that hasn't aired."""
    row = db.execute(_aired_counts([title_id])).one_or_none()
    return row.aired if row is not None else None


class EpisodeCounts(NamedTuple):
    """An entry's regular episodes: aired by today, and aired but not watched.
    Both None for a film, a book and a show whose episode catalog is unknown."""

    aired: int | None = None
    left: int | None = None


def episodes_left(status: WatchStatus, aired: int, regular_watched: int) -> int:
    """How many aired regular episodes are still to watch. None are left of a
    completed entry, whose episodes may not have been ticked one by one. A
    watch counter set by hand can be lower than the entry's specials, or higher
    than what has aired: neither goes past the ends."""
    if status == WatchStatus.completed:
        return 0
    return max(0, aired - max(0, regular_watched))


def episode_counts(db: Session, which: ColumnElement[bool]) -> dict[int, EpisodeCounts]:
    """Entry id -> its EpisodeCounts, for the shows among the entries ``which``
    selects, in one query. An entry without counts is absent."""
    chosen = (
        select(LibraryEntry.id, LibraryEntry.title_id, LibraryEntry.status, LibraryEntry.episodes_watched)
        .join(Title, Title.id == LibraryEntry.title_id)
        .where(which, Title.media_type == MediaType.tv_show)
        .cte("chosen")
    )
    aired = _aired_counts(select(chosen.c.title_id)).subquery()
    specials = _specials_counts(select(chosen.c.id)).subquery()
    regular_watched = chosen.c.episodes_watched - func.coalesce(specials.c.specials, 0)
    rows = db.execute(
        select(chosen.c.id, chosen.c.status, aired.c.aired, regular_watched)
        .join(aired, aired.c.title_id == chosen.c.title_id)
        .outerjoin(specials, specials.c.media_item_id == chosen.c.id)
    )
    return {
        entry_id: EpisodeCounts(aired_total, episodes_left(status, aired_total, watched))
        for entry_id, status, aired_total, watched in rows
    }


def prefetch_episode_counts(db: Session, entries: Collection[LibraryEntry]) -> None:
    """Counts the episodes of all ``entries`` in one query and keeps the result
    on the session, where LibraryEntry's episodes_aired and episodes_left look
    first. For an answer that only reads: the counts don't follow a later change."""
    ids = [entry.id for entry in entries]
    if ids:
        counts = episode_counts(db, LibraryEntry.id.in_(ids))
        db.info["episode_counts_by_entry"] = {entry_id: counts.get(entry_id, EpisodeCounts()) for entry_id in ids}


def completed_seasons(db: Session, item: LibraryEntry, season: int | None = None) -> list[int]:
    """The seasons of `item`'s show the owner has fully watched, ascending:
    every episode of the season that has aired, per the synced Episode
    catalog, has a watch row. `season` limits the check to that one season.

    A season the catalog knows no aired episode of is never complete: with
    nothing to compare against there is no telling the last watched episode
    was the last one. An unaired or undated episode doesn't hold a season
    back, so a season still airing is complete while the owner is caught up
    and stops being so when its next episode airs."""
    conditions = [Episode.title_id == item.title_id, Episode.air_date.isnot(None), Episode.air_date <= utc_today()]
    if season is not None:
        conditions.append(Episode.season == season)
    unwatched = ~exists().where(
        EpisodeWatch.media_item_id == item.id,
        EpisodeWatch.season == Episode.season,
        EpisodeWatch.episode == Episode.episode_number,
    )
    # Two set-returning queries, one row per season: the seasons with an aired
    # episode, less those with an aired episode that has no watch.
    aired = set(db.scalars(select(Episode.season).where(*conditions).distinct()))
    behind = set(db.scalars(select(Episode.season).where(*conditions, unwatched).distinct()))
    return sorted(aired - behind)


def season_is_complete(db: Session, item: LibraryEntry, season: int) -> bool:
    """Whether the owner has watched every aired episode of `season`."""
    return bool(completed_seasons(db, item, season))


def resolve_status(item: LibraryEntry, db: Session) -> None:
    """Recompute `item.status` from `item.episodes_watched` (the caller keeps
    that counter current). No commit."""
    specials = specials_watched(db, [item.id]).get(item.id, 0)
    apply_status(item, aired_episode_total(item.title_id, db), specials)


def apply_status(item: LibraryEntry, aired: int | None, specials: int, *, keep_user_completion: bool = False) -> None:
    """resolve_status with the title's aired-episode total (aired_episode_total)
    and the entry's specials count (specials_watched) already known: a caller
    resolving many entries computes both once. None ``aired`` falls back to the
    flat Title.total_episodes count.

    ``keep_user_completion`` is for a caller that did not just change the
    entry's watches (a TMDB refresh). A completed entry with no counted progress
    on an ended show is then the user's own completion, not an auto-promotion
    to undo, so it stays completed. Unmarking the last episode goes through
    resolve_status without the flag and still reverts it. Under the flag, an airing show with nothing
    counted reopens to watching, never want_to_watch."""
    total = aired if aired is not None else item.total_episodes
    user_completed = keep_user_completion and item.episodes_watched == 0 and not show_is_airing(item.title_ref)
    if total and item.episodes_watched - specials >= total:
        item.status = caught_up_status(item)
    elif total and item.status == WatchStatus.completed and not user_completed:
        # no longer every episode is watched — undo the auto-promotion.
        # Guarded on `total`: a film has no episode concept (`total` None),
        # so a completed film is never demoted here.
        # A refresh reaching here (keep_user_completion) is on an airing show or has episodes counted:
        # it reopens to watching, never want_to_watch.
        keeps_watching = item.episodes_watched > 0 or keep_user_completion
        item.status = WatchStatus.watching if keeps_watching else WatchStatus.want_to_watch
    elif item.episodes_watched > 0 and item.status == WatchStatus.want_to_watch:
        item.status = WatchStatus.watching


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
    specials = specials_watched(db, [entry.id for entry in entries])  # likewise one count of specials
    for entry in entries:
        before = entry.status
        apply_status(entry, aired, specials.get(entry.id, 0), keep_user_completion=True)
        if entry.status != before:
            _log.info(
                "entry %s of title %s: %s -> %s after show_status changed to %r",
                entry.id,
                title.id,
                before.value,
                entry.status.value,
                title.show_status,
            )
