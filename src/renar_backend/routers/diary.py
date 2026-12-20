#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/14 00:22:43.482192
Revised: 2026/12/20 17:56:48.944608

Diary: the caller's watch log, newest first — every watched episode, every
watched film and every finished book, each with its date and its rating.

One row per watched episode (`episode_watches`), one per watched film and
one per finished book (`media_items.last_watched_at`). A rewatch never adds a second one: a film
moves to its latest date, an episode keeps the date it was first watched. A
show as a whole has no entry of its own: finishing it is already the entry
of its last episode.
"""

import logging
from dataclasses import dataclass
from datetime import UTC, date, datetime, time, timedelta
from typing import Literal

from fastapi import APIRouter, BackgroundTasks, Depends, HTTPException, Query, status
from sqlalchemy import Integer, String, cast, func, literal, literal_column, null, select, tuple_, union_all
from sqlalchemy.orm import Session, joinedload

from ..constants import MAX_UTC_OFFSET_MINUTES
from ..database import get_db
from ..models import Episode, EpisodeWatch, LibraryEntry, MediaType, Title, User, WatchEvent, WatchStatus
from ..schemas import PG_INT32_MAX, DiaryEntryOut
from ..schemas.media import APP_LANGUAGE
from ..tmdb.tmdb_store import localized_titles, warm_title_translations
from ..users.auth import get_current_user

router = APIRouter(prefix="/diary", tags=["diary"])
_log = logging.getLogger(__name__)

EPISODE = "episode"
FILM = "film"
BOOK = "book"
# The kinds watched (read) as a whole: one diary row per finished title (item 74).
_WHOLE_ITEM_KINDS = {FILM: MediaType.film, BOOK: MediaType.book}
DEFAULT_PAGE_SIZE = 50
MAX_PAGE_SIZE = 100
# how many not-yet-translated titles one request may queue for background
# translation: enough for a page, bounded so one call can't fan out widely
_MAX_WARMUP_PER_REQUEST = 15


_ONE_MINUTE = literal_column("interval '1 minute'")


def _local_time(rows, default_offset: int):
    """A watch's moment shifted onto the wall clock it was seen on: its own
    offset (utc_offset_minutes), else the request's `default_offset`. Ranges
    and the order compare these, so one day's watches sit together."""
    return rows.c.watched_at + func.coalesce(rows.c.utc_offset_minutes, default_offset) * _ONE_MINUTE


def _utc_midnight(day: date) -> datetime:
    """Midnight opening `day`, as a UTC instant for a comparison with
    `_local_time`, which has already moved each watch onto the local clock."""
    return datetime.combine(day, time.min, tzinfo=UTC)


@dataclass(frozen=True)
class _Window:
    """The days a diary query keeps. `since`/`until` are calendar days, both
    included, read at `utc_offset` minutes east of UTC. `end_utc_offset` is
    the offset in force at the end of `until` when it differs from the start's
    (a range crossing a clock change); None means the same offset."""

    since: date | None
    until: date | None
    utc_offset: int = 0
    end_utc_offset: int | None = None


def _episode_watches(user_id: int):
    return (
        select(
            literal(EPISODE, String).label("kind"),
            EpisodeWatch.media_item_id.label("item_id"),
            EpisodeWatch.season.label("season"),
            EpisodeWatch.episode.label("episode"),
            EpisodeWatch.watched_at.label("watched_at"),
            EpisodeWatch.rating.label("rating"),
            EpisodeWatch.id.label("row_id"),
            EpisodeWatch.utc_offset_minutes.label("utc_offset_minutes"),
            EpisodeWatch.date_origin.label("date_origin"),
            EpisodeWatch.screen.label("screen"),
            EpisodeWatch.provider_id.label("provider_id"),
        )
        .join(LibraryEntry, LibraryEntry.id == EpisodeWatch.media_item_id)
        .where(LibraryEntry.user_id == user_id)
    )


def _whole_item_watches(user_id: int, kind: str):
    """A finished film's or book's one diary row (``kind`` FILM or BOOK)."""
    # a film's clock is that of its newest whole-film watch event (item 59)
    newest_event = (
        select(WatchEvent.utc_offset_minutes)
        .where(
            WatchEvent.media_item_id == LibraryEntry.id,
            WatchEvent.season.is_(None),
            WatchEvent.episode.is_(None),
        )
        .order_by(WatchEvent.watched_at.desc(), WatchEvent.id.desc())
        .limit(1)
    )
    newest_event_offset = newest_event.scalar_subquery()
    newest_event_origin = newest_event.with_only_columns(WatchEvent.date_origin).scalar_subquery()
    newest_event_screen = newest_event.with_only_columns(WatchEvent.screen).scalar_subquery()
    newest_event_provider = newest_event.with_only_columns(WatchEvent.provider_id).scalar_subquery()
    return (
        select(
            literal(kind, String).label("kind"),
            LibraryEntry.id.label("item_id"),
            cast(null(), Integer).label("season"),
            cast(null(), Integer).label("episode"),
            LibraryEntry.last_watched_at.label("watched_at"),
            LibraryEntry.rating.label("rating"),
            LibraryEntry.id.label("row_id"),
            newest_event_offset.label("utc_offset_minutes"),
            newest_event_origin.label("date_origin"),
            newest_event_screen.label("screen"),
            newest_event_provider.label("provider_id"),
        )
        .join(Title, Title.id == LibraryEntry.title_id)
        .where(
            LibraryEntry.user_id == user_id,
            Title.media_type == _WHOLE_ITEM_KINDS[kind],
            # last_watched_at is also stamped when a film or book is merely
            # started ("watching"); only a completed one counts as watched
            LibraryEntry.status == WatchStatus.completed,
            LibraryEntry.last_watched_at.is_not(None),
        )
    )


def _watch_rows(user_id: int, kind: str | None, window: _Window):
    """One SELECT over every source, as (kind, item_id, season, episode,
    watched_at, rating, row_id) rows, limited to `window`."""
    since, until, utc_offset_minutes = window.since, window.until, window.utc_offset
    end_utc_offset_minutes = window.utc_offset if window.end_utc_offset is None else window.end_utc_offset
    sources = {EPISODE: _episode_watches(user_id), **{k: _whole_item_watches(user_id, k) for k in _WHOLE_ITEM_KINDS}}
    rows = union_all(*([sources[kind]] if kind else sources.values())).subquery("watches")
    query = select(rows)
    if since is not None:
        query = query.where(_local_time(rows, utc_offset_minutes) >= _utc_midnight(since))
    if until is not None and until < date.max:  # date.max has no day after it, and nothing to cut off
        query = query.where(_local_time(rows, end_utc_offset_minutes) < _utc_midnight(until + timedelta(days=1)))
    # kind and row_id only break ties between watches stamped in the same
    # instant (a bulk "mark season watched"), so paging never skips or
    # repeats a row; episodes of one bulk mark then read last episode first
    return query.order_by(
        _local_time(rows, utc_offset_minutes).desc(),
        rows.c.kind,
        rows.c.season.desc(),
        rows.c.episode.desc(),
        rows.c.row_id.desc(),
    )


@dataclass(frozen=True)
class _Paging:
    page: int
    page_size: int


@dataclass(frozen=True)
class _DiaryQuery:
    paging: _Paging
    window: _Window
    kind: str | None
    lang: str | None


def _paging(
    page: int = Query(default=1, ge=1, le=PG_INT32_MAX),  # the OFFSET it makes must fit a bigint
    page_size: int = Query(default=DEFAULT_PAGE_SIZE, ge=1, le=MAX_PAGE_SIZE),
) -> _Paging:
    return _Paging(page, page_size)


def _diary_window(
    since: date | None = Query(default=None, alias="from"),
    until: date | None = Query(default=None, alias="to"),
    utc_offset: int = Query(default=0, ge=-MAX_UTC_OFFSET_MINUTES, le=MAX_UTC_OFFSET_MINUTES),
    utc_offset_to: int | None = Query(default=None, ge=-MAX_UTC_OFFSET_MINUTES, le=MAX_UTC_OFFSET_MINUTES),
) -> _Window:
    return _Window(since, until, utc_offset, utc_offset_to)


def _diary_query(
    paging: _Paging = Depends(_paging),
    window: _Window = Depends(_diary_window),
    kind: Literal["film", "episode", "book"] | None = Query(default=None, alias="type"),
    lang: str | None = Query(default=None, pattern=APP_LANGUAGE),
) -> _DiaryQuery:
    return _DiaryQuery(paging, window, kind, lang)


def _diary_entries(db: Session, rows) -> dict[int, LibraryEntry]:
    return {
        e.id: e
        for e in db.query(LibraryEntry)
        .options(
            joinedload(LibraryEntry.title_ref),
            joinedload(LibraryEntry.custom_poster_image),
            joinedload(LibraryEntry.owner),
        )
        .filter(LibraryEntry.id.in_({r.item_id for r in rows}))
    }


def _diary_episode_names(db: Session, rows, entries: dict[int, LibraryEntry]) -> dict:
    # An entry deleted between the two reads of list_diary is missing from `entries`: its row is left out.
    episode_keys = {
        (entries[r.item_id].title_id, r.season, r.episode) for r in rows if r.kind == EPISODE and r.item_id in entries
    }
    if not episode_keys:
        return {}
    return {
        (title_id, season, number): name
        for title_id, season, number, name in db.query(
            Episode.title_id, Episode.season, Episode.episode_number, Episode.name
        ).filter(tuple_(Episode.title_id, Episode.season, Episode.episode_number).in_(episode_keys))
    }


def _diary_translations(
    db: Session, background_tasks: BackgroundTasks, entries: dict[int, LibraryEntry], *, lang: str | None
) -> dict[int, str]:
    """Localized titles for the page, in `lang`; titles not translated yet
    are queued for warming after the response."""
    if not lang or lang == "en":
        return {}
    title_ids = sorted({e.title_id for e in entries.values()})
    translations = localized_titles(db, title_ids, lang)
    translatable = {e.title_id for e in entries.values() if e.title_ref.tmdb_id is not None}  # TMDB titles only
    missing = [tid for tid in title_ids if tid not in translations and tid in translatable]
    if missing:
        background_tasks.add_task(warm_title_translations, missing[:_MAX_WARMUP_PER_REQUEST], lang)
    return translations


def _diary_item(row, entry: LibraryEntry, translations: dict[int, str], *, episode_names: dict) -> dict:
    title = entry.title_ref
    return {
        "type": row.kind,
        "item_id": entry.id,
        "title_id": title.id,
        "media_type": title.media_type,
        "title": translations.get(title.id) or title.title,
        "poster_url": entry.poster_url,
        "watched_at": row.watched_at,
        "utc_offset_minutes": row.utc_offset_minutes,
        "date_origin": row.date_origin,
        "screen": row.screen,
        "provider_id": row.provider_id,
        "rating": row.rating,
        "season": row.season,
        "episode": row.episode,
        "episode_name": episode_names.get((title.id, row.season, row.episode)),
    }


@router.get("", response_model=list[DiaryEntryOut])
def list_diary(
    background_tasks: BackgroundTasks,
    query: _DiaryQuery = Depends(_diary_query),
    db: Session = Depends(get_db),
    user: User = Depends(get_current_user),
):
    """The caller's watched episodes and films and finished books, newest first.

    `type` keeps only films, only episodes or only books; `from`/`to` keep only watches
    on those days (both included). A watch's day is the local day of its own
    offset (`utc_offset_minutes`, null when unknown); a watch without one
    uses `utc_offset`. Without offsets, the days are UTC days unless `utc_offset`
    (minutes east of UTC) says where the caller's midnight falls: a client
    that groups entries by its local day sends its own offset, so the range
    it asks for is the range it shows. `utc_offset` is the offset at the
    midnight that opens `from`; `utc_offset_to` is the one at the midnight
    that closes `to`, sent when a clock change falls inside the range
    (it defaults to `utc_offset`). A page shorter than `page_size` is
    the last one. `lang` localizes titles the same way GET /media does.
    """
    window = query.window
    if window.since is not None and window.until is not None and window.since > window.until:
        raise HTTPException(status_code=status.HTTP_422_UNPROCESSABLE_CONTENT, detail="`from` must not be after `to`")
    paging = query.paging
    rows = db.execute(
        _watch_rows(user.id, query.kind, window).offset((paging.page - 1) * paging.page_size).limit(paging.page_size)
    ).all()
    if not rows:
        return []
    entries = _diary_entries(db, rows)
    episode_names = _diary_episode_names(db, rows, entries)
    translations = _diary_translations(db, background_tasks, entries, lang=query.lang)
    # an entry deleted between the two reads has no row to show: it is left out
    return [
        _diary_item(row, entries[row.item_id], translations, episode_names=episode_names)
        for row in rows
        if row.item_id in entries
    ]
