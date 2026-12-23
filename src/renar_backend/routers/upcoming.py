#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/07/07 13:25:15.990684
Revised: 2026/12/23 12:59:11.395511

Upcoming releases for tracked titles: next episodes and film premieres.
"""

import logging
import time
from dataclasses import dataclass
from datetime import date
from typing import Annotated

from fastapi import APIRouter, BackgroundTasks, Depends, HTTPException, Query
from sqlalchemy import and_, case, func, or_, select
from sqlalchemy.orm import Session, aliased

from ..catalog.titles import WITH_TITLE_GENRES
from ..database import SessionLocal, get_db
from ..models import Episode, LibraryEntry, MediaType, Title, User, WatchStatus, utc_today
from ..schemas import UpcomingItemOut
from ..tmdb.tmdb_episodes import sync_show_episodes
from ..users.auth import get_current_user
from ._paging import ListPage, list_page

router = APIRouter(prefix="/upcoming", tags=["upcoming"])
_log = logging.getLogger(__name__)

# Cap on how much live TMDB-syncing time /upcoming/history does inline. The
# common case (already-synced shows, or nothing new) costs nothing but
# indexed DB reads regardless of this budget — this only bounds the rare
# case of several newly-tracked/never-synced shows landing in the same
# request, so one bad batch can't turn into a multi-minute response. Titles
# that don't get their turn before the budget runs out are still caught up,
# just via a background task instead of this response.
_HISTORY_SYNC_BUDGET_S = 3.0


def _tv_entry(entry: LibraryEntry, title: Title, today: date) -> dict:
    when = title.next_episode_air_date
    return {
        "item_id": entry.id,
        "media_type": "tv_show",
        "title": title.title,
        "title_id": title.id,
        "poster_url": entry.poster_url,
        "date": when.isoformat(),
        "days_until": (when - today).days,
        "season": title.next_episode_season,
        "episode": title.next_episode_number,
        "episode_name": title.next_episode_name,
    }


def _film_entry(entry: LibraryEntry, title: Title, today: date) -> dict:
    when = title.release_date
    return {
        "item_id": entry.id,
        "media_type": "film",
        "title": title.title,
        "title_id": title.id,
        "poster_url": entry.poster_url,
        "date": when.isoformat(),
        "days_until": (when - today).days,
        "season": None,
        "episode": None,
        "episode_name": None,
    }


# The day an entry is about: a show's next episode, or a film's release.
_NEXT_DAY = case((Title.media_type == MediaType.tv_show, Title.next_episode_air_date), else_=Title.release_date)


@dataclass(frozen=True)
class _UpcomingFilter:
    """The filters in the query string of GET /upcoming."""

    status_filter: WatchStatus | None = None
    media_type: MediaType | None = None


def _upcoming_query(db: Session, user_id: int, wanted: _UpcomingFilter, *, today: date):
    """What airs or opens today or later (today still counts), soonest first. One entry per title
    and user, so the title id breaks a day's ties and pages never overlap."""
    query = (
        db.query(LibraryEntry, Title)
        .join(Title, LibraryEntry.title_id == Title.id)
        .options(*WITH_TITLE_GENRES)
        .filter(
            LibraryEntry.user_id == user_id,
            Title.tmdb_id.isnot(None),
            _NEXT_DAY >= today,  # noqa: SIM300 a column, not a constant
            or_(
                and_(
                    Title.media_type == MediaType.tv_show,
                    LibraryEntry.status != WatchStatus.dropped,
                ),
                # only unreleased films the user still wants to watch
                and_(
                    Title.media_type == MediaType.film,
                    LibraryEntry.status == WatchStatus.want_to_watch,
                ),
            ),
        )
    )
    if wanted.status_filter is not None:
        query = query.filter(LibraryEntry.status == wanted.status_filter)
    if wanted.media_type is not None:
        query = query.filter(Title.media_type == wanted.media_type)
    return query.order_by(_NEXT_DAY, Title.id)


@router.get("", response_model=list[UpcomingItemOut])
def get_upcoming(
    wanted: _UpcomingFilter = Depends(),
    page: ListPage = Depends(list_page),
    db: Session = Depends(get_db),
    user: User = Depends(get_current_user),
):
    today = utc_today()
    # Next-episode/release-date data is synced onto Title in the background
    # (notifier.run_periodic) and on add/visit (refresh_title_details), so
    # this is a plain DB read — no per-title TMDB round trips on the request path.
    soonest_first = _upcoming_query(db, user.id, wanted, today=today)
    return [_upcoming_entry(entry, title, today) for entry, title in page.of(soonest_first)]


def _upcoming_entry(entry: LibraryEntry, title: Title, today: date) -> dict:
    """A show's next episode or a film's release. The query holds only those
    two types (a book has no TMDB id and nothing airs: item 74)."""
    match title.media_type:
        case MediaType.tv_show:
            return _tv_entry(entry, title, today)
        case MediaType.film:
            return _film_entry(entry, title, today)
        case _:
            raise ValueError(f"nothing upcoming for media type {title.media_type!r}")


def _whole_days(entries: list[dict], limit: int) -> list[dict]:
    """The first `limit` entries, plus the rest of the last one's day: the
    next page starts before that day, so anything cut from it (a season
    released at once) would never be shown."""
    if len(entries) <= limit:
        return entries
    last_day = entries[limit - 1]["date"]
    return entries[:limit] + [e for e in entries[limit:] if e["date"] == last_day]


def _sync_episodes_background(title_id: int) -> None:
    """Runs after the response is sent (see get_upcoming_history's
    background_tasks.add_task below) — its own DB session, since the
    request-scoped one is already closed by the time this fires."""
    with SessionLocal() as db:
        title = db.get(Title, title_id)
        if title is None:
            return
        try:
            sync_show_episodes(db, title)
        except Exception:
            _log.exception("background episode sync failed for title %s", title_id)


@dataclass(frozen=True)
class _HistoryQuery:
    """The query string of GET /upcoming/history."""

    status_filter: WatchStatus | None = None
    media_type: MediaType | None = None
    before: str | None = None
    limit: Annotated[int, Query(ge=1, le=100)] = 20


@dataclass(frozen=True)
class _HistoryCut:
    """What one history page keeps: the status filter, the day the history
    stops before, today (for days_until) and the page size."""

    status_filter: WatchStatus | None
    cutoff: date
    today: date
    limit: int


def _history_cutoff(before: str | None, today: date) -> date:
    """The day the history stops before: the `before` cursor, or today. A cursor
    after today is cut to today, so an episode not yet aired never reads as history."""
    if before is None:
        # today's own releases belong to /upcoming (an episode airing today
        # and a film released today both count as "upcoming" — see
        # _tv_entry/_film_entry above); cutting off at today rather than
        # tomorrow keeps them from also showing up here as "history"
        return today
    try:
        return min(date.fromisoformat(before), today)
    except ValueError as exc:
        raise HTTPException(status_code=422, detail=f"Invalid date: {before!r}") from exc


def _backfill_episodes(db: Session, background_tasks: BackgroundTasks, tv_titles: list[Title]) -> None:
    """Sync each tracked show's episodes, bounded by _HISTORY_SYNC_BUDGET_S:
    this endpoint's latency used to scale with TMDB's, for every season of
    every tracked show, on every call, and a handful of slow/retrying titles
    could (and did) block the whole response for a minute or more. Once the
    budget's spent, remaining titles are caught up via background_tasks
    instead of this response; sync_show_episodes itself skips seasons already
    fully captured, so a synced show still costs only cheap DB reads."""
    sync_deadline = time.monotonic() + _HISTORY_SYNC_BUDGET_S
    for title in tv_titles:
        if time.monotonic() >= sync_deadline:
            background_tasks.add_task(_sync_episodes_background, title.id)
            continue
        sync_show_episodes(db, title, deadline=sync_deadline)


def _ranked_episodes(db: Session, title_ids, cut: _HistoryCut) -> list[Episode]:
    """Aired episodes of ``title_ids`` before the cutoff, at most ``cut.limit``
    per title. One query: a window function caps each title's contribution at
    `limit` rows, since the global top-`limit` by date can never draw more than
    that from a single title. rank(), not row_number(): episodes sharing the
    last date all come along (see _whole_days)."""
    rank = func.rank().over(partition_by=Episode.title_id, order_by=Episode.air_date.desc()).label("rank")
    ranked = (
        db.query(Episode, rank)
        .filter(
            Episode.title_id.in_(title_ids),
            Episode.air_date.isnot(None),
            Episode.air_date < cut.cutoff,
        )
        .subquery()
    )
    RankedEpisode = aliased(Episode, ranked)
    return db.query(RankedEpisode).filter(ranked.c.rank <= cut.limit).all()


def _tv_history(db: Session, background_tasks: BackgroundTasks, user_id: int, *, cut: _HistoryCut) -> list[dict]:
    tv_query = (
        db.query(LibraryEntry, Title)
        .join(Title, LibraryEntry.title_id == Title.id)
        .options(*WITH_TITLE_GENRES)
        .filter(
            LibraryEntry.user_id == user_id,
            Title.media_type == MediaType.tv_show,
            Title.tmdb_id.isnot(None),
            LibraryEntry.status != WatchStatus.dropped,
        )
    )
    if cut.status_filter is not None:
        tv_query = tv_query.filter(LibraryEntry.status == cut.status_filter)
    tv_rows = tv_query.all()
    # Backfilled lazily here (through the same persistent TMDB cache
    # season_tmdb() uses) so a show's history shows up on the first request
    # rather than waiting for the periodic background job.
    _backfill_episodes(db, background_tasks, [title for _, title in tv_rows])
    entry_by_title_id = {title.id: (entry, title) for entry, title in tv_rows}
    if not entry_by_title_id:
        return []
    items = []
    for ep in _ranked_episodes(db, entry_by_title_id.keys(), cut):
        entry, title = entry_by_title_id[ep.title_id]
        items.append({
            "item_id": entry.id,
            "media_type": "tv_show",
            "title": title.title,
            "title_id": title.id,
            "poster_url": entry.poster_url,
            "date": ep.air_date.isoformat(),
            "days_until": (ep.air_date - cut.today).days,
            "season": ep.season,
            "episode": ep.episode_number,
            "episode_name": ep.name,
        })
    return items


def _film_history_query(db: Session, user_id: int, cut: _HistoryCut):
    """The released films of the history before the cutoff, as a query (no ordering, no limit)."""
    film_query = (
        db.query(LibraryEntry)
        .join(Title, LibraryEntry.title_id == Title.id)
        .filter(
            LibraryEntry.user_id == user_id,
            Title.media_type == MediaType.film,
            Title.tmdb_id.isnot(None),
            LibraryEntry.status != WatchStatus.dropped,
            Title.release_date.isnot(None),
            Title.release_date < cut.cutoff,
        )
    )
    if cut.status_filter is not None:
        film_query = film_query.filter(LibraryEntry.status == cut.status_filter)
    return film_query


def _film_history(db: Session, user_id: int, cut: _HistoryCut) -> list[dict]:
    """The films of the page, ranked by release date in SQL: the newest ``cut.limit``
    plus any sharing the last one's day (rank(), as _ranked_episodes does for TV), which is
    the set _whole_days keeps. A library of films is never loaded whole for one page."""
    rank = func.rank().over(order_by=Title.release_date.desc())
    ranked = (
        _film_history_query(db, user_id, cut)
        .with_entities(LibraryEntry.id.label("id"), rank.label("rank"))
        .order_by(None)
        .subquery()
    )
    top_ids = select(ranked.c.id).where(ranked.c.rank <= cut.limit)
    rows = (
        db.query(LibraryEntry, Title)
        .join(Title, LibraryEntry.title_id == Title.id)
        .options(*WITH_TITLE_GENRES)
        .filter(LibraryEntry.id.in_(top_ids))
        .all()
    )
    return [
        {
            "item_id": entry.id,
            "media_type": "film",
            "title": title.title,
            "title_id": title.id,
            "poster_url": entry.poster_url,
            "date": title.release_date.isoformat(),
            "days_until": (title.release_date - cut.today).days,
            "season": None,
            "episode": None,
            "episode_name": None,
        }
        for entry, title in rows
    ]


@router.get("/history", response_model=list[UpcomingItemOut])
def get_upcoming_history(
    background_tasks: BackgroundTasks,
    query: _HistoryQuery = Depends(),
    db: Session = Depends(get_db),
    user: User = Depends(get_current_user),
):
    """Past releases: aired TV episodes and released films for tracked
    titles, most recent first. `before` (an ISO date from a previous
    page's oldest entry) pages further into the past. A page never ends
    mid-day, so it can hold more than `limit` entries."""
    today = utc_today()
    cut = _HistoryCut(query.status_filter, _history_cutoff(query.before, today), today, query.limit)
    out = []
    if query.media_type is None or query.media_type == MediaType.tv_show:
        out.extend(_tv_history(db, background_tasks, user.id, cut=cut))
    if query.media_type is None or query.media_type == MediaType.film:
        out.extend(_film_history(db, user.id, cut))
    # a book (item 74) has no air or release dates: nothing to add for it
    out.sort(key=lambda e: e["date"], reverse=True)
    return _whole_days(out, cut.limit)
