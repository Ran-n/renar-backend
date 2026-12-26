#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/07/07 13:25:15.286403
Revised: 2026/12/26 18:39:45.459436
"""

# File-size reason: one cohesive unit for now; splitting it is tracked as B29.

import logging
from dataclasses import dataclass, replace
from typing import Annotated

from fastapi import APIRouter, BackgroundTasks, Depends, HTTPException, Path, Query, Response, status
from sqlalchemy import func, or_
from sqlalchemy.exc import IntegrityError
from sqlalchemy.orm import Session, joinedload

from ..badges.hooks import after_watch
from ..catalog.entry_snapshot import take_add_snapshot
from ..catalog.progress import (
    EpisodeCounts,
    completed_seasons,
    episode_counts,
    prefetch_episode_counts,
    resolve_status,
    season_is_complete,
)
from ..catalog.status_history import history_newest_first
from ..catalog.title_ids import resolve_title, surviving_title_ids
from ..catalog.titles import (
    WITH_TITLE_GENRES,
    TitleSpec,
    escape_like,
    fill_from_spec,
    find_or_create_title,
)
from ..catalog.watch_dates import (
    ITEM_SCOPE,
    Scope,
    WatchDateError,
    WatchMoment,
    WatchNotFound,
    cache_rating,
    check_moment,
    check_rewatch_date,
    episode_watch,
    latest_event,
    latest_rewatch,
    mirror_cache_rating,
    newest_film_event,
    newest_watch_at,
    refresh_last_watched,
    reset_last_watched,
    set_event_date,
    set_first_watch,
    sync_rating_cache,
)
from ..catalog.watch_next import watch_next_page
from ..catalog.watch_places import (
    Placement,
    WatchPlaceError,
    set_episode_place,
    set_event_place,
    set_film_place,
    with_inherited_place,
)
from ..database import constraint_failure, get_db, is_unique_violation
from ..events import publish as publish_event
from ..image_urls import artwork_id_of_source
from ..media.image_service import gc_image, image_row_for
from ..media.image_utils import BACKDROP_MAX, POSTER_MAX, decode_b64_image, normalize_jpeg
from ..models import (
    DateOrigin,
    Edition,
    Episode,
    EpisodeCustomStill,
    EpisodeRatingAggregate,
    EpisodeWatch,
    LibraryEntry,
    MediaType,
    SeasonRating,
    Title,
    TmdbCache,
    User,
    WatchEvent,
    WatchStatus,
    prefetch_episode_cache,
    utc_today,
    utcnow,
)
from ..schemas import (
    PG_INT32_MAX,
    CustomPosterSet,
    EpisodeBulk,
    EpisodeListOut,
    EpisodeRatingOut,
    EpisodeSet,
    EpisodeStillOut,
    LibraryEntryCreate,
    LibraryEntryOut,
    LibraryEntryUpdate,
    MediaKeyOut,
    RatingsBatchRequest,
    RatingsSummaryOut,
    RewatchCreate,
    StatusChangeOut,
    TitleRatingOut,
    UndoRewatchOut,
    WatchDateEdit,
    WatchDateSet,
    WatchEventDateEdit,
    WatchEventOut,
    WatchEventRatingUpdate,
    WatchPlaceEdit,
    WatchPlaceSet,
)
from ..schemas.media import APP_LANGUAGE
from ..tmdb import watch_providers
from ..tmdb.tmdb_episodes import ensure_seasons_synced, sync_show_episodes
from ..tmdb.tmdb_store import (
    localized_titles,
    refresh_title_details,
    warm_title_translations,
)
from ..users.auth import get_current_user, require_premium
from ._book_editions import (
    ChosenEdition,
    NamedEdition,
    edition_for_title,
    edition_on_update,
    give_edition,
    named_edition_for_create,
)
from ._book_entries import book_title
from ._client_clock import client_utc_offset
from ._media_fields import (
    WHOLE_ITEM_TYPES,
    derive_book_status,
    fill_finished_pages,
    moves_last_watched,
    refuse_wrong_type_fields,
)
from ._paging import DEFAULT_LIST_LIMIT, PAGE_SIZE_HEADER, ListLimit, ListOffset
from ._picture_sources import artwork_source_url, download_artwork
from ._row_refresh import refresh_or_404
from .title_query import TitleQuery, check_media_type, find_named_title, locked_title_for_reference

router = APIRouter(prefix="/media", tags=["media"])
_log = logging.getLogger(__name__)

# cap on how many titles get a background translation fetch per list_media
# call — bounds worst-case TMDB load for a user with a huge library switching
# language for the first time; the rest warm up over subsequent requests.
_MAX_WARMUP_PER_REQUEST = 15

# Most entries a single GET /media returns, by plan. The page size is a
# premium setting the app enforces, but a script with a free account could
# otherwise make this 1 GB server build 500 full entries per request. 240 is
# the largest size the app offers. Asking for more gets the capped page (not
# a 422) so older apps keep working; X-Page-Size tells them the size used.
_FREE_PAGE_CAP = 60
_PREMIUM_PAGE_CAP = 240

# Path bounds for a season (0 = specials) and an episode (some shows number
# a pilot 0).
_SEASON = Path(ge=0, le=PG_INT32_MAX)
_EPISODE = Path(ge=0, le=PG_INT32_MAX)


def _get_owned_item(item_id: int, user: User, db: Session) -> LibraryEntry:
    item = db.get(LibraryEntry, item_id)
    if item is None or item.user_id != user.id:
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Not found")
    return item


def _lock_entry(item: LibraryEntry, db: Session) -> None:
    """Hold the entry's row until the commit and reload it, so two requests
    changing its watches (a double tap, two quick toggles) take turns: each
    sees the other's rows instead of inserting them twice or counting without
    them. Take it after any TMDB sync, which commits."""
    db.flush()
    if db.query(LibraryEntry.id).filter(LibraryEntry.id == item.id).with_for_update().first() is None:
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Not found")  # deleted meanwhile
    db.refresh(item)


def _require_show(item: LibraryEntry) -> None:
    if item.media_type != MediaType.tv_show:
        raise HTTPException(status_code=status.HTTP_422_UNPROCESSABLE_CONTENT, detail="Only a TV show has episodes")


@dataclass(frozen=True)
class _MediaListQuery:
    """The query string of GET /media: the filters, the order and the page."""

    media_type: MediaType | None = None
    status_filter: WatchStatus | None = None
    search: str | None = None
    lang: Annotated[str | None, Query(pattern=APP_LANGUAGE)] = None
    favorites_only: bool = False
    order_by: str | None = None
    limit: ListLimit = DEFAULT_LIST_LIMIT
    offset: ListOffset = 0


def _search_filter(db: Session, search: str):
    """Titles whose creation-time text, language-independent original name, or
    any language's title cached from TMDB matches ``search`` — so a search in
    the user's own language finds a title they viewed in it (e.g. a Spanish
    title cached because some user viewed it in Spanish)."""
    _safe_search = escape_like(search)
    cached_match = db.query(TmdbCache.title_id).filter(
        TmdbCache.kind == "details",
        or_(
            TmdbCache.payload["title"].astext.ilike(f"%{_safe_search}%", escape="\\"),
            TmdbCache.payload["name"].astext.ilike(f"%{_safe_search}%", escape="\\"),
        ),
    )
    return or_(
        Title.title.ilike(f"%{_safe_search}%", escape="\\"),
        Title.original_title.ilike(f"%{_safe_search}%", escape="\\"),
        Title.id.in_(cached_match),
    )


def _filtered_media_query(db: Session, user_id: int, params: _MediaListQuery):
    query = db.query(LibraryEntry).join(Title).options(*WITH_TITLE_GENRES).filter(LibraryEntry.user_id == user_id)
    if params.media_type is not None:
        query = query.filter(Title.media_type == params.media_type)
    if params.status_filter is not None:
        query = query.filter(LibraryEntry.status == params.status_filter)
    if params.favorites_only:
        query = query.filter(LibraryEntry.is_favorite.is_(True))
    if params.search:
        query = query.filter(_search_filter(db, params.search))
    return query


def _page_size(params: _MediaListQuery, user: User) -> int:
    """The entries this page may hold: what was asked for, capped by the plan."""
    return min(params.limit, _PREMIUM_PAGE_CAP if user.is_premium else _FREE_PAGE_CAP)


def _ordered_page(query, params: _MediaListQuery, limit: int) -> list[LibraryEntry]:
    """One page of ``query``, at most ``limit`` entries, in the requested order."""
    # "last_watched" is opt-in (Home's in-progress preview) rather than the
    # default: Library's own browsing keeps the "most recently touched at
    # all" order everyone expects. Which entries Home shows and in what
    # order lives in catalog/watch_next.py.
    if params.order_by == "last_watched":
        return watch_next_page(query, params.offset, limit)
    # id breaks ties between entries touched in the same instant (an
    # import), so pages never overlap or skip one
    query = query.order_by(LibraryEntry.updated_at.desc(), LibraryEntry.id.desc())
    return query.offset(params.offset).limit(limit).all()


def _localize_entries(db: Session, background_tasks: BackgroundTasks, entries: list, *, lang: str | None) -> None:
    """Show each entry's title in ``lang`` where it's cached; queue the rest for warming."""
    if not (lang and lang != "en" and entries):
        return
    translations = localized_titles(db, [e.title_id for e in entries], lang)
    missing_ids = []
    for entry in entries:
        found = translations.get(entry.title_id)
        if found:
            entry._display_title = found
        elif entry.title_ref.tmdb_id is not None:  # only TMDB has translations: not books or typed-in titles
            missing_ids.append(entry.title_id)  # one entry per title per user (uq_user_title): no duplicates
    if missing_ids:
        background_tasks.add_task(warm_title_translations, missing_ids[:_MAX_WARMUP_PER_REQUEST], lang)


@router.get("", response_model=list[LibraryEntryOut])
def list_media(
    background_tasks: BackgroundTasks,
    response: Response,
    params: _MediaListQuery = Depends(),
    db: Session = Depends(get_db),
    user: User = Depends(get_current_user),
):
    limit = _page_size(params, user)
    response.headers[PAGE_SIZE_HEADER] = str(limit)
    entries = _ordered_page(_filtered_media_query(db, user.id, params), params, limit)
    prefetch_episode_cache(db, (e.title_id for e in entries))
    prefetch_episode_counts(db, entries)
    _localize_entries(db, background_tasks, entries, lang=params.lang)
    return entries


def _media_key(row, counts: EpisodeCounts) -> dict:
    """One row of GET /media/keys, from the columns list_media_keys selects."""
    is_book = row.media_type == MediaType.book
    return {
        "media_type": row.media_type.value,
        "title_id": row.title_id,
        "title": row.title,
        "url": row.url,
        "entry_id": row.entry_id,
        "status": row.status,
        "episodes_aired": counts.aired,
        "episodes_left": counts.left,
        "pages_read": row.pages_read if is_book else None,
        "pages_total": row.pages_total if is_book else None,
    }


@router.get("/keys", response_model=list[MediaKeyOut])
def list_media_keys(db: Session = Depends(get_db), user: User = Depends(get_current_user)):
    """Lightweight rows for every entry in the user's library — just enough
    (what names the title, and how far its reader is) for the "already in my
    library" marks and bars Explore needs. Deliberately unbounded (no
    `limit`/`offset`, unlike list_media): that check needs the whole library
    in one shot, but skips the WITH_TITLE_GENRES joins and full LibraryEntryOut
    shape list_media carries per row, so it stays cheap even for a large
    library."""
    rows = (
        db.query(
            LibraryEntry.id.label("entry_id"),
            LibraryEntry.status,
            LibraryEntry.url,
            LibraryEntry.pages_read,
            Title.id.label("title_id"),
            Title.media_type,
            Title.title,
            # LibraryEntry.pages_total, read without loading the entries
            func.coalesce(LibraryEntry.edition_pages, Edition.page_count, Title.page_count).label("pages_total"),
        )
        .join(Title, LibraryEntry.title_id == Title.id)
        .outerjoin(Edition, LibraryEntry.edition_id == Edition.id)
        .filter(LibraryEntry.user_id == user.id)
        .all()
    )
    counts = episode_counts(db, LibraryEntry.user_id == user.id)
    return [_media_key(row, counts.get(row.entry_id, EpisodeCounts())) for row in rows]


@router.get("/by-title/{title_id}", response_model=LibraryEntryOut)
def get_media_by_title(
    title_id: int = Path(ge=1, le=PG_INT32_MAX),
    db: Session = Depends(get_db),
    user: User = Depends(get_current_user),
):
    """The caller's entry for one title (a title id from the catalog), for a
    title's detail page: one entry, without paging through list_media. 404 when
    the caller has none."""
    title_row = resolve_title(db, title_id)
    item = db.query(LibraryEntry).filter(LibraryEntry.user_id == user.id, LibraryEntry.title_id == title_row.id).first()
    if item is None:
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Not found")
    return item


def _existing_title(db: Session, data: LibraryEntryCreate) -> Title | None:
    """The catalog title a POST names by its id, checked against its kind. Locked
    for the add (locked_title_for_reference), so the title cleanup keeps it."""
    if data.title_id is None:
        return None
    title_row = locked_title_for_reference(db, data.title_id)
    check_media_type(title_row, data.media_type)
    return title_row


def _title_for_new_entry(db: Session, data: LibraryEntryCreate, named: Title | None) -> Title:
    if data.media_type == MediaType.book:
        return book_title(db, data, named)  # filled from Open Library
    if named is not None:
        # an add onto a catalog stub takes the caller's runtime, count, poster, year and genres (item 84)
        spec = TitleSpec(
            data.media_type,
            title=data.title,
            year=data.year,
            poster_url=data.poster_url,
            runtime_minutes=data.runtime_minutes,
            total_episodes=data.total_episodes,
            genres=data.genres,
        )
        fill_from_spec(db, named, spec)
        refresh_title_details(db, named)  # the catalog's details, best-effort
        return named
    title = find_or_create_title(
        db,
        TitleSpec(
            data.media_type,
            title=data.title,
            year=data.year,
            poster_url=data.poster_url,
            runtime_minutes=data.runtime_minutes,
            total_episodes=data.total_episodes,
            genres=data.genres,
        ),
    )
    # populate overview/status/etc. now that the title exists; best-effort
    # (usually served from the in-memory TMDB cache — the client was just
    # on the detail page) and never blocks the add
    refresh_title_details(db, title)
    return title


def _refuse_duplicate(db: Session, user_id: int, title: Title) -> None:
    duplicate = (
        db.query(LibraryEntry).filter(LibraryEntry.user_id == user_id, LibraryEntry.title_id == title.id).first()
    )
    if duplicate:
        raise HTTPException(
            status_code=status.HTTP_409_CONFLICT,
            detail="You already saved this title",
        )


def _completes_a_show(data: LibraryEntryCreate) -> bool:
    """Whether the add marks a show's aired episodes watched: it is added as
    completed, and the request gave no count of its own."""
    return (
        data.media_type == MediaType.tv_show
        and data.status == WatchStatus.completed
        and "episodes_watched" not in data.model_fields_set
    )


def _fetch_for_entry(
    db: Session, title: Title, data: LibraryEntryCreate, *, choice: tuple[NamedEdition | None, str | None]
) -> ChosenEdition | None:
    """Everything the new entry needs from the catalogs, before any of it is
    written: a completed show's episodes, and a book's edition (``choice``:
    the one the body named, and the language to guess in). The title is
    committed first, so no network call holds a transaction open: that lets go
    of its lock, so it is marked seen now and the title cleanup leaves it."""
    title.last_seen_at = utcnow()
    db.commit()
    if _completes_a_show(data):
        sync_show_episodes(db, title)
    named, language = choice
    return edition_for_title(title, named, language)


def _add_entry(db: Session, user_id: int, title: Title, *, data: LibraryEntryCreate) -> LibraryEntry:
    """The new entry, flushed: create_media commits it with its edition, first
    watch and rating, so a failure in any of them leaves no entry behind."""
    item = LibraryEntry(
        user_id=user_id,
        title_id=title.id,
        url=data.url,
        status=data.status,
        # rating is NOT set here: _write_rating() below is the single write
        # path so the WatchEvent.rating history column stays in sync.
        notes=data.notes,
        current_season=data.current_season,
        current_episode=data.current_episode,
        episodes_watched=data.episodes_watched,
        pages_read=data.pages_read,
        edition_pages=data.edition_pages,
        is_favorite=data.is_favorite,
        # same rule as update_media: adding straight into "watching" (or
        # "completed", the no-episodes film case) is itself a watch signal
        last_watched_at=utcnow() if data.status in (WatchStatus.watching, WatchStatus.completed) else None,
        **take_add_snapshot(db, title, user_id),
    )
    db.add(item)
    item.title_ref = title
    fill_finished_pages(item)
    try:
        db.flush()
    except IntegrityError as exc:
        db.rollback()
        if not is_unique_violation(exc, "uq_user_title"):
            _log.error(
                "adding a library entry failed on a constraint that is not a duplicate: %s", constraint_failure(exc)
            )
            raise
        # Two simultaneous adds for the same title raced past _refuse_duplicate:
        # the same 409 as there.
        raise HTTPException(
            status_code=status.HTTP_409_CONFLICT,
            detail="You already saved this title",
        ) from None
    return item


def _record_initial_watch(db: Session, item: LibraryEntry, data: LibraryEntryCreate, *, moment: WatchMoment) -> None:
    """Record the initial watch event so this viewing has a WatchEvent to
    attach a rating to. Only for statuses that imply an actual watch
    happened right now. Items created as want_to_watch don't get one yet
    (they'll get one when the user later transitions the status or rates via
    _write_rating's fallback — see docs/design-decisions.md). Doesn't commit."""
    # The same rules as PATCH's _sync_watch_events, so adding a title and
    # then setting its status give the same rows: only a film or book gets a
    # whole-item watch event, and a show added as completed has its aired
    # episodes marked watched (unless the request gave its own count).
    if item.media_type in WHOLE_ITEM_TYPES and data.status in (WatchStatus.watching, WatchStatus.completed):
        db.add(_watch_event(item, ITEM_SCOPE, moment, is_initial=True))
    if _completes_a_show(data):
        _mark_aired_watched(item, db, replace(moment, origin=DateOrigin.bulk))
    if data.rating is not None:
        _write_rating(db, item, ITEM_SCOPE, rating=data.rating)


@router.post("", response_model=LibraryEntryOut, status_code=status.HTTP_201_CREATED)
def create_media(
    data: LibraryEntryCreate,
    db: Session = Depends(get_db),
    user: User = Depends(get_current_user),
    utc_offset: int | None = Depends(client_utc_offset),
):
    refuse_wrong_type_fields(data.media_type, data.model_fields_set)
    implied = {"pages_read": data.pages_read} | ({"status": data.status} if "status" in data.model_fields_set else {})
    derive_book_status(data.media_type, data.status, implied)
    data = data.model_copy(update={"status": implied.get("status", data.status)})
    named_title = _existing_title(db, data)
    is_book = data.media_type == MediaType.book
    work_id = named_title.openlibrary_work_id if named_title is not None and is_book else None
    named = named_edition_for_create(db, data, work_id)
    title = _title_for_new_entry(db, data, named_title)
    _refuse_duplicate(db, user.id, title)
    edition = _fetch_for_entry(db, title, data, choice=(named, data.language or user.language))
    title = locked_title_for_reference(
        db, title.id
    )  # the commit above let go of it: the title cleanup must not take it
    item = _add_entry(db, user.id, title, data=data)
    give_edition(db, item, edition)
    _record_initial_watch(db, item, data, moment=WatchMoment(utcnow(), utc_offset))
    db.commit()
    db.refresh(item)
    publish_event(user.id, "library_changed")
    after_watch(db, user.id)
    return item


@router.get("/ratings", response_model=TitleRatingOut)
def title_ratings(
    where: TitleQuery = Depends(),
    db: Session = Depends(get_db),
    user: User = Depends(get_current_user),
):
    """Renar average+count for one title, read straight off
    Title.rating_sum/rating_count — a running total a database trigger keeps
    in sync on every media_items rating write (see db_triggers.py), not a
    live aggregate over every LibraryEntry row recomputed on every call."""
    title_row = find_named_title(db, where)
    if title_row is None or title_row.rating_count == 0:
        return {"average": None, "count": 0}
    return {"average": round(title_row.rating_sum / title_row.rating_count), "count": title_row.rating_count}


@router.post("/ratings/batch", response_model=dict[str, TitleRatingOut])
def title_ratings_batch(
    data: RatingsBatchRequest,
    db: Session = Depends(get_db),
    user: User = Depends(get_current_user),
):
    """Renar average+count for many titles at once — explore grids need one
    rating per card without firing a request per card, and a request-per-card
    approach doesn't scale to a page of 20-40 results. Same trigger-maintained
    columns as `title_ratings`, just selected for a whole batch of titles at
    once instead of one. Keyed by the title id asked for (a merged title's old
    id answers under the id it was asked by)."""
    asked = surviving_title_ids(db, data.title_ids)
    rows = (
        db.query(Title.id, Title.rating_sum, Title.rating_count)
        .filter(Title.id.in_(set(asked.values())), Title.rating_count > 0)
        .all()
    )
    by_id = {title_id: (rating_sum, rating_count) for title_id, rating_sum, rating_count in rows}
    return {
        str(asked_id): {"average": round(by_id[survivor][0] / by_id[survivor][1]), "count": by_id[survivor][1]}
        for asked_id, survivor in asked.items()
        if survivor in by_id
    }


@dataclass(frozen=True)
class _EpisodeQuery:
    """The query string naming one episode of a series by its title id."""

    title_id: Annotated[int, Query(ge=1, le=PG_INT32_MAX)]
    season: Annotated[int, Query(ge=0, le=PG_INT32_MAX)]
    episode: Annotated[int, Query(ge=0, le=PG_INT32_MAX)]  # a pilot may be 0, as the writes allow


@router.get("/episode-ratings", response_model=TitleRatingOut)
def episode_ratings(
    where: _EpisodeQuery = Depends(),
    db: Session = Depends(get_db),
    user: User = Depends(get_current_user),
):
    """Renar average+count for one episode, across every user's own
    EpisodeWatch.rating for it — the per-episode counterpart to
    `title_ratings`. Reads EpisodeRatingAggregate, a trigger-maintained
    running total (see db_triggers.py) keyed by (title_id, season, episode),
    instead of live-joining/aggregating every EpisodeWatch row for it."""
    title_row = resolve_title(db, where.title_id)
    check_media_type(title_row, MediaType.tv_show)
    agg = (
        db.query(EpisodeRatingAggregate)
        .filter(
            EpisodeRatingAggregate.title_id == title_row.id,
            EpisodeRatingAggregate.season == where.season,
            EpisodeRatingAggregate.episode == where.episode,
        )
        .first()
    )
    if agg is None or agg.rating_count == 0:
        return {"average": None, "count": 0}
    return {"average": round(agg.rating_sum / agg.rating_count), "count": agg.rating_count}


@router.get("/episode-ratings/show", response_model=list[EpisodeRatingOut])
def show_episode_ratings(
    title_id: int = Query(ge=1, le=PG_INT32_MAX),
    db: Session = Depends(get_db),
    user: User = Depends(get_current_user),
):
    """Renar average+count for every rated episode of one show, ordered by
    season then episode: the whole-show form of `episode_ratings`, for a
    caller that shows a grade per episode (the episode-grade share card)
    and must not fire one request per episode. Episodes nobody has rated
    are simply absent. An unknown title_id answers 404 "Not found" (as
    `resolve_title` does everywhere); a title that is not a show is 422 "That title is of another media type"."""
    title_row = resolve_title(db, title_id)
    check_media_type(title_row, MediaType.tv_show)
    rows = (
        db.query(EpisodeRatingAggregate)
        .filter(EpisodeRatingAggregate.title_id == title_row.id, EpisodeRatingAggregate.rating_count > 0)
        .order_by(EpisodeRatingAggregate.season, EpisodeRatingAggregate.episode)
        .all()
    )
    return [
        {
            "season": r.season,
            "episode": r.episode,
            "average": round(r.rating_sum / r.rating_count),
            "count": r.rating_count,
        }
        for r in rows
    ]


@dataclass
class _StatusHistoryQuery:
    """The page of GET .../status-history."""

    limit: Annotated[int, Query(ge=1, le=200)] = 200
    offset: Annotated[int, Query(ge=0)] = 0


@router.get("/{item_id}/status-history", response_model=list[StatusChangeOut])
def list_status_history(
    item_id: int,
    query: _StatusHistoryQuery = Depends(),
    db: Session = Depends(get_db),
    user: User = Depends(get_current_user),
):
    """Every status this title has had, newest first, with the moment each
    was set (None when it isn't known). Owner only, like the other routes of
    this entry."""
    item = _get_owned_item(item_id, user, db)
    rows = history_newest_first(db, item.id, limit=query.limit, offset=query.offset)
    return [{"status": row.status, "changed_at": row.changed_at} for row in rows]


@router.get("/{item_id}", response_model=LibraryEntryOut)
def get_media(
    item_id: int,
    db: Session = Depends(get_db),
    user: User = Depends(get_current_user),
):
    return _get_owned_item(item_id, user, db)


def _derive_season_episode(item: LibraryEntry, db: Session) -> None:
    """Best-effort fill-in for current_season/current_episode from the
    title's Episode catalog (ordered by season, episode_number), so the
    season-relative display (e.g. "3x05") also works for the coarse
    "+1 episodes_watched" flow, not just per-episode tracking. Never
    overrides a season/episode the caller set explicitly in this same
    request — see update_media."""
    if not item.episodes_watched:
        return
    episodes = (
        db.query(Episode)
        .filter(Episode.title_id == item.title_id)
        .order_by(Episode.season, Episode.episode_number)
        .all()
    )
    if not episodes:
        return
    ep = episodes[min(item.episodes_watched, len(episodes)) - 1]
    item.current_season, item.current_episode = ep.season, ep.episode_number


def _mark_all_aired_watched(item: LibraryEntry, db: Session, moment: WatchMoment) -> None:
    """Fill in EpisodeWatch rows for every already-aired episode the user
    hasn't marked yet — used when a show is set straight to "completed"
    without per-episode tracking. Only episodes with a known air_date in the
    past are touched, so a still-airing show never gets future/unannounced
    episodes marked watched out from under it. _sync_progress (called at the
    end) uses the same aired-only count as its completion threshold, so an
    ended show keeps the "completed" status the caller just set, while a
    still-airing one settles on "watching" (catalog/progress.py)."""
    sync_show_episodes(db, item.title_ref)
    _mark_aired_watched(item, db, moment)


def _mark_aired_watched(item: LibraryEntry, db: Session, moment: WatchMoment) -> None:
    """_mark_all_aired_watched once the show's episodes are synced: no network
    call and no commit."""
    _lock_entry(item, db)
    aired = (
        db.query(Episode)
        .filter(Episode.title_id == item.title_id, Episode.air_date.isnot(None), Episode.air_date <= utc_today())
        .all()
    )
    if not aired:
        return
    existing = {(w.season, w.episode) for w in db.query(EpisodeWatch).filter(EpisodeWatch.media_item_id == item.id)}
    moment = with_inherited_place(db, item.id, moment)
    for ep in aired:
        if (ep.season, ep.episode_number) not in existing:
            _mark_episode(db, item, Scope(ep.season, ep.episode_number), moment=moment)
    # sessions here are autoflush=False (see database.py) and _sync_progress
    # re-queries EpisodeWatch: it must see the inserts above
    db.flush()
    _sync_progress(item, db)


def _relink_to_existing(item: LibraryEntry, existing: Title, db: Session) -> None:
    """Move an unmatched entry onto a catalog title that already exists."""
    dup = db.query(LibraryEntry).filter_by(user_id=item.user_id, title_id=existing.id).first()
    if dup is not None:
        raise HTTPException(
            status_code=status.HTTP_409_CONFLICT,
            detail=(
                f"You already have {dup.title_ref.title!r} tracked in your library under that catalog "
                "match — remove one of the two duplicate entries instead of relinking."
            ),
        )
    item.title_ref = existing  # the relationship too, not only the id: later steps read item.title_ref
    try:
        db.flush()
    except IntegrityError as exc:
        db.rollback()
        if not is_unique_violation(exc, "uq_user_title"):
            _log.error(
                "relinking a library entry failed on a constraint that is not a duplicate: %s", constraint_failure(exc)
            )
            raise
        # a concurrent add or relink of the same title won the race past the check above
        raise HTTPException(
            status_code=status.HTTP_409_CONFLICT,
            detail="You already have this title tracked in your library under that catalog match",
        ) from None


def _relink_catalog(item: LibraryEntry, title_id: int, db: Session) -> None:
    """Point an unmatched entry (its title has no catalog id) at the catalog
    title the user picked via the "Link to catalog" search on the title page — the
    manual fix for entries that came out of an import with no match (see
    TODO.md's "Transient TMDB failures permanently degrade an
    entry"). Only usable while the entry is still unmatched; already-linked
    entries can't be re-pointed through here.
    """
    title_row = item.title_ref
    if title_row.tmdb_id is not None or title_row.openlibrary_work_id is not None:
        raise HTTPException(
            status_code=status.HTTP_422_UNPROCESSABLE_CONTENT,
            detail="Entry is already linked to a catalog title",
        )
    picked = locked_title_for_reference(db, title_id)  # locked: the title cleanup can't delete it before the relink
    if picked.media_type != item.media_type or not _is_catalog_match(picked):
        raise HTTPException(
            status_code=status.HTTP_422_UNPROCESSABLE_CONTENT,
            detail="That title is not a catalog match for this entry",
        )
    # The picked title already holds the match (its TMDB id, or a book's Open
    # Library work), so the entry moves onto it: no TMDB call, nothing to backfill.
    _relink_to_existing(item, picked, db)
    refresh_title_details(db, picked)  # the picked title's details, best-effort, as an add does


def _relink(db: Session, item: LibraryEntry, changed: dict, *, language: str | None) -> None:
    """Relink first, so an edition named in the same PATCH is checked against
    the book it now belongs to; a relinked book that names none gets a guess,
    as a book added by its catalog title does."""
    _relink_catalog(item, changed.pop("title_id"), db)
    if item.media_type == MediaType.book and "edition_id" not in changed and "isbn" not in changed:
        give_edition(db, item, edition_for_title(item.title_ref, None, language))
        db.commit()


def _is_catalog_match(title_row: Title) -> bool:
    """Whether a catalog title carries its match: a film's or show's TMDB id, a book's Open Library work id."""
    if title_row.media_type == MediaType.book:
        return title_row.openlibrary_work_id is not None
    return title_row.tmdb_id is not None


def _apply_fields(item: LibraryEntry, changed: dict, db: Session) -> None:
    """Write the changed fields onto the entry (update_media has refused any
    of another media type first). A progress change without an explicit
    season/episode re-derives them; a book set to finished has read its
    known length."""
    for field, value in changed.items():
        setattr(item, field, value)
    if "episodes_watched" in changed and "current_season" not in changed and "current_episode" not in changed:
        _derive_season_episode(item, db)
    if item.status == WatchStatus.completed:  # after the change: a later edition_pages or edition change counts too
        fill_finished_pages(item)


@dataclass(frozen=True)
class _StatusChange:
    """The fields a PATCH changed, the status before it, and when it happened."""

    changed: dict
    old_status: WatchStatus
    moment: WatchMoment


def _sync_watch_events(db: Session, item: LibraryEntry, change: _StatusChange) -> None:
    """Keep the item's whole-item watch events in step with a status change."""
    changed, moment = change.changed, change.moment
    # Setting status -> completed directly (not via per-episode toggles)
    # otherwise leaves zero EpisodeWatch rows behind: episodes_watched stays
    # untouched, so per-episode ratings/rewatch have no data for a show the
    # user just told us they're done with. Backfill every already-aired
    # episode as watched — unless the caller also gave an explicit
    # episodes_watched count of their own, which wins instead.
    if (
        changed.get("status") == WatchStatus.completed
        and item.media_type == MediaType.tv_show
        and "episodes_watched" not in changed
    ):
        _mark_all_aired_watched(item, db, replace(moment, origin=DateOrigin.bulk))
    # For a film, a status transition into watching/completed is "this is
    # their first watch" — create an initial WatchEvent so there's a row to
    # attach a rating to. Guard: only when no film-scope WatchEvent exists yet
    # (idempotent: a repeated status set doesn't double-count watches).
    if (
        item.media_type in WHOLE_ITEM_TYPES
        and change.old_status == WatchStatus.watching
        and changed.get("status") == WatchStatus.completed
    ):
        # finishing a film that was in progress: its first watch is the finishing moment
        initial = newest_film_event(db, item.id)
        if initial is not None and initial.is_initial:
            initial.watched_at = moment.watched_at
            initial.utc_offset_minutes = moment.utc_offset_minutes
    if (
        item.media_type in WHOLE_ITEM_TYPES
        and changed.get("status") in (WatchStatus.watching, WatchStatus.completed)
        and not db.query(WatchEvent)
        .filter(WatchEvent.media_item_id == item.id, WatchEvent.season.is_(None), WatchEvent.episode.is_(None))
        .first()
    ):
        db.add(_watch_event(item, ITEM_SCOPE, moment, is_initial=True))
    # Reverting all the way back to "want to watch" is "this was never
    # watched" for the whole-item scope — matches the episode-level unmark
    # rule (set_episode/bulk_episodes): without this, switching status back
    # to want_to_watch left every whole-item WatchEvent and the rating cache
    # behind, so re-completing it later showed a stale rating from a "watch"
    # that, per the status field, never happened. Only the season=None/
    # episode=None scope is touched — a show's per-episode EpisodeWatch/
    # WatchEvent data is untouched by status changes today and stays that way.
    if changed.get("status") == WatchStatus.want_to_watch and change.old_status != WatchStatus.want_to_watch:
        db.query(WatchEvent).filter(
            WatchEvent.media_item_id == item.id,
            WatchEvent.season.is_(None),
            WatchEvent.episode.is_(None),
        ).delete()
        reset_last_watched(db, item)  # the removed watches may have been the stamp's date
        item.rating = None


@router.patch("/{item_id}", response_model=LibraryEntryOut)
def update_media(
    item_id: int,
    data: LibraryEntryUpdate,
    db: Session = Depends(get_db),
    user: User = Depends(get_current_user),
    utc_offset: int | None = Depends(client_utc_offset),
):
    item = _get_owned_item(item_id, user, db)
    changed = data.model_dump(exclude_unset=True)
    refuse_wrong_type_fields(item.media_type, set(changed), entry_id=item.id)
    if "title_id" in changed:  # never null: LibraryEntryUpdate refuses that (422)
        _relink(db, item, changed, language=user.language)  # a book's guessed edition commits
    # Locked after the relink, which can commit: the reads below and the watch events written from them
    # see the entry as it is now, and a delete meanwhile is a 404.
    _lock_entry(item, db)
    old_status = item.status
    derive_book_status(item.media_type, old_status, changed)
    moved_on = moves_last_watched(item, changed, old_status)  # before the fields change: compares old values
    edition_on_update(db, item, changed)
    # Pop rating BEFORE the setattr loop so it goes through _write_rating
    # (the single write path that keeps WatchEvent.rating in sync with the
    # LibraryEntry.rating cache column — see docs/design-decisions.md).
    # LibraryEntryUpdate.rating is not TV-only, so this applies to both films
    # and shows (both use season=None for the item-level rating scope).
    _MISSING = object()
    rating_change = changed.pop("rating", _MISSING)
    _apply_fields(item, changed, db)
    _sync_watch_events(db, item, _StatusChange(changed, old_status, WatchMoment(utcnow(), utc_offset)))
    # Coarse progress (no per-episode rows) is still the user asserting a
    # watch happened, so it has to move last_watched_at the same as the
    # per-episode path does — everything else this endpoint can touch
    # (favorite, rating, notes, url, status on its own) must NOT.
    #
    # status -> watching is included too: a show manually flipped to
    # "watching" (no episodes marked yet) is exactly the case where the user
    # most wants it to surface on Home right away, instead of sitting at the
    # bottom of the list until they separately go mark an episode watched.
    # status -> completed also counts — a film has no episode rows at all,
    # so "mark this watched" for one IS this status change and nothing else.
    if moved_on:
        item.last_watched_at = utcnow()
    # Apply rating change through the write-through helper AFTER any
    # WatchEvent-creation above so the helper can find the new event as the
    # "latest" for this scope.
    if rating_change is not _MISSING:
        # Again: marking a show completed syncs its episodes, which commits and so ends the lock above.
        _lock_entry(item, db)
        _write_rating(db, item, ITEM_SCOPE, rating=rating_change)
    db.commit()
    refresh_or_404(db, item)
    publish_event(user.id, "library_changed")
    if "status" in changed:
        after_watch(db, user.id)
    return item


@router.delete("/{item_id}", status_code=status.HTTP_204_NO_CONTENT)
def delete_media(
    item_id: int,
    db: Session = Depends(get_db),
    user: User = Depends(get_current_user),
):
    item = _get_owned_item(item_id, user, db)
    old_poster_image_id = item.custom_poster_image_id
    old_backdrop_image_id = item.custom_backdrop_image_id
    # The rows themselves go with the entry (LibraryEntry.episode_custom_stills
    # cascades), but their images are shared, content-addressed store rows —
    # they need the same explicit GC pass the poster/backdrop overrides get, or
    # a deleted entry's stills stay on disk forever with nothing referencing them.
    old_still_image_ids = {
        sid
        for (sid,) in db.query(EpisodeCustomStill.still_image_id).filter(EpisodeCustomStill.media_item_id == item.id)
    }
    db.delete(item)
    gc_image(old_poster_image_id, db)
    gc_image(old_backdrop_image_id, db)
    for still_image_id in old_still_image_ids:
        gc_image(still_image_id, db)
    db.commit()
    publish_event(user.id, "library_changed")
    after_watch(db, user.id)


# ---------- custom posters and backdrops (premium) ----------


def _resolve_raw_image(data: CustomPosterSet, size: str) -> bytes:
    """Return raw image bytes from either a base64 upload or a catalog picture
    (its artwork id, at the size this kind of picture is kept at)."""
    return decode_b64_image(data.image_b64) if data.image_b64 else download_artwork(data.artwork_id, size)


def _normalized_picture(data: CustomPosterSet, size: str, db: Session) -> bytes:
    """The picture as it is kept. The connection goes back to the pool first (nothing
    was written yet): a download or a decode can take long, or wait its turn."""
    db.commit()
    return normalize_jpeg(_resolve_raw_image(data, size), POSTER_MAX if size == "w500" else BACKDROP_MAX)


def _artwork_source(data: CustomPosterSet, size: str) -> str | None:
    """The catalog URL a picked artwork came from, kept with the image so the picker can show it."""
    return artwork_source_url(data.artwork_id, size) if data.artwork_id else None


def _swap_image(item: LibraryEntry, attr: str, new_image_id: int, *, db: Session) -> None:
    """Replace the image FK on `attr` and have the old one collected."""
    old_image_id = getattr(item, attr)
    setattr(item, attr, new_image_id)
    if old_image_id != new_image_id:
        gc_image(old_image_id, db)


@router.put("/{item_id}/poster", response_model=LibraryEntryOut)
def set_custom_poster(
    item_id: int,
    data: CustomPosterSet,
    db: Session = Depends(get_db),
    user: User = Depends(require_premium),
):
    """Premium: override this entry's poster with an upload or a picture from
    the catalog (downloaded server-side). Only touches the user's own entry —
    the shared Title poster is never modified."""
    item = _get_owned_item(item_id, user, db)
    raw = _normalized_picture(data, "w500", db)
    new_id = image_row_for(raw, db, source_url=_artwork_source(data, "w500")).id
    _swap_image(item, "custom_poster_image_id", new_id, db=db)
    db.commit()
    refresh_or_404(db, item)
    return item


@router.delete("/{item_id}/poster", response_model=LibraryEntryOut)
def clear_custom_poster(
    item_id: int,
    db: Session = Depends(get_db),
    user: User = Depends(get_current_user),
):
    """Clearing works without premium: a lapsed subscriber can always go
    back to the default poster."""
    item = _get_owned_item(item_id, user, db)
    old_image_id = item.custom_poster_image_id
    item.custom_poster_image_id = None
    gc_image(old_image_id, db)
    db.commit()
    refresh_or_404(db, item)
    return item


@router.put("/{item_id}/backdrop", response_model=LibraryEntryOut)
def set_custom_backdrop(
    item_id: int,
    data: CustomPosterSet,
    db: Session = Depends(get_db),
    user: User = Depends(require_premium),
):
    """Premium: override this entry's backdrop with an upload or a picture from
    the catalog (downloaded server-side). Only touches the user's own entry —
    the shared Title backdrop is never modified."""
    item = _get_owned_item(item_id, user, db)
    raw = _normalized_picture(data, "w780", db)
    new_id = image_row_for(raw, db, source_url=_artwork_source(data, "w780")).id
    _swap_image(item, "custom_backdrop_image_id", new_id, db=db)
    db.commit()
    refresh_or_404(db, item)
    return item


@router.delete("/{item_id}/backdrop", response_model=LibraryEntryOut)
def clear_custom_backdrop(
    item_id: int,
    db: Session = Depends(get_db),
    user: User = Depends(get_current_user),
):
    """Clearing works without premium: a lapsed subscriber can always go
    back to the default backdrop."""
    item = _get_owned_item(item_id, user, db)
    old_image_id = item.custom_backdrop_image_id
    item.custom_backdrop_image_id = None
    gc_image(old_image_id, db)
    db.commit()
    refresh_or_404(db, item)
    return item


# ---------- custom episode stills (premium) ----------


def _get_custom_still(item: LibraryEntry, season: int, episode: int, *, db: Session) -> EpisodeCustomStill | None:
    return (
        db.query(EpisodeCustomStill)
        .filter(
            EpisodeCustomStill.media_item_id == item.id,
            EpisodeCustomStill.season == season,
            EpisodeCustomStill.episode == episode,
        )
        .first()
    )


@dataclass(frozen=True)
class _EpisodePath:
    """The path of one episode of a library item."""

    item_id: int
    season: int = _SEASON
    episode: int = _EPISODE


@router.put("/{item_id}/episodes/{season}/{episode}/still", response_model=EpisodeStillOut)
def set_custom_episode_still(
    data: CustomPosterSet,
    path: _EpisodePath = Depends(),
    db: Session = Depends(get_db),
    user: User = Depends(require_premium),
):
    """Premium: override this episode's still with an upload or a picture from
    the catalog, same rules/shape as the item-level poster/backdrop overrides.
    Kept on its own table rather than EpisodeWatch — a still may be set on an
    episode the user hasn't watched yet, and a watch row's mere existence
    already means "watched" elsewhere in this file."""
    item = _get_owned_item(path.item_id, user, db)
    _require_show(item)
    raw = _normalized_picture(data, "original", db)
    _lock_entry(item, db)
    still = _get_custom_still(item, path.season, path.episode, db=db)
    img = image_row_for(raw, db, source_url=_artwork_source(data, "original"))
    old_image_id = still.still_image_id if still else None
    if still is None:
        still = EpisodeCustomStill(
            media_item_id=item.id, season=path.season, episode=path.episode, still_image_id=img.id
        )
        db.add(still)
    else:
        still.still_image_id = img.id
    if old_image_id != img.id:
        gc_image(old_image_id, db)
    db.commit()
    return {"still_url": f"/images/{img.hash}", "still_artwork_id": artwork_id_of_source(img.source_url)}


@router.delete("/{item_id}/episodes/{season}/{episode}/still", response_model=EpisodeStillOut)
def clear_custom_episode_still(
    path: _EpisodePath = Depends(),
    db: Session = Depends(get_db),
    user: User = Depends(get_current_user),
):
    """Clearing works without premium: a lapsed subscriber can always go
    back to the default still."""
    item = _get_owned_item(path.item_id, user, db)
    still = _get_custom_still(item, path.season, path.episode, db=db)
    if still is not None:
        old_image_id = still.still_image_id
        db.delete(still)
        gc_image(old_image_id, db)
    db.commit()
    return {"still_url": None, "still_artwork_id": None}


# ---------- per-episode tracking ----------


def _sync_progress(item: LibraryEntry, db: Session) -> None:
    """Recompute counters/status from the episode_watches rows (status rules:
    catalog/progress.py's resolve_status), without a commit. Only for a write that
    changed those rows: an entry without any has progress the user typed in,
    which this would reset to 0. The position follows the last row left, and is cleared when none is.
    Changed rows must be flushed first."""
    watches = db.query(EpisodeWatch).filter(EpisodeWatch.media_item_id == item.id).all()
    item.episodes_watched = len(watches)
    if watches:
        last = max(watches, key=lambda w: (w.season, w.episode))
        item.current_season, item.current_episode = last.season, last.episode
    else:  # the last episode row went with this write: its position goes too
        item.current_season = item.current_episode = None
    # The stamp follows the rows the write left: unmarking the last episode
    # (with no whole-item watch either) clears it, rather than keeping a removed watch's date.
    db.flush()
    item.last_watched_at = newest_watch_at(db, item.id)
    resolve_status(item, db)
    db.flush()


def _ratings_summary(item: LibraryEntry, db: Session) -> dict:
    ep_ratings = [
        w.rating
        for w in db.query(EpisodeWatch)
        .filter(EpisodeWatch.media_item_id == item.id, EpisodeWatch.rating.isnot(None))
        .all()
    ]
    episode_avg = round(sum(ep_ratings) / len(ep_ratings)) if ep_ratings else None
    all_episodes_rated = bool(item.total_episodes) and len(ep_ratings) >= item.total_episodes
    combined = round((item.rating + episode_avg) / 2) if item.rating and episode_avg and all_episodes_rated else None
    # is_initial=True events are first-watch events, not rewatches; NULL (the
    # marker every new rewatch event is written with) and False count as rewatches.
    rewatch_count = (
        db.query(WatchEvent)
        .filter(
            WatchEvent.media_item_id == item.id,
            WatchEvent.season.is_(None),
            WatchEvent.is_initial.is_not(True),
        )
        .count()
    )
    return {
        "overall_rating": item.rating,
        "episode_avg": episode_avg,
        "combined_score": combined,
        "rated_episodes": len(ep_ratings),
        "rewatch_count": rewatch_count,
        # item fields _sync_progress may have just changed (status can
        # auto-promote/demote on an episode toggle) — carried here so a
        # caller can update its own copy of the item without a follow-up
        # GET just to pick up the new status/progress
        "item_status": item.status,
        "item_episodes_watched": item.episodes_watched,
        "item_current_season": item.current_season,
        "item_current_episode": item.current_episode,
    }


def _rewatch_counts(db: Session, media_item_id: int) -> dict[tuple[int, int], int]:
    """Rewatches per (season, episode). is_initial=True events are first-watch
    events; every other event (NULL, the rewatch marker, or False) is a rewatch."""
    return {
        (s, e): c
        for s, e, c in db.query(WatchEvent.season, WatchEvent.episode, func.count(WatchEvent.id))
        .filter(
            WatchEvent.media_item_id == media_item_id,
            WatchEvent.season.isnot(None),
            WatchEvent.is_initial.is_not(True),
        )
        .group_by(WatchEvent.season, WatchEvent.episode)
        .all()
    }


def _custom_stills_out(db: Session, item: LibraryEntry) -> list[dict]:
    """Custom stills exist independently of watch status, so they're listed
    separately rather than folded into `watched`; only served while the owner
    is premium (kept but not served once premium lapses, same rule as the
    item-level poster/backdrop overrides)."""
    if not item.owner.is_premium:
        return []
    return [
        {
            "season": s.season,
            "episode": s.episode,
            "still_url": f"/images/{s.still_image.hash}",
            "still_artwork_id": artwork_id_of_source(s.still_image.source_url),
        }
        for s in db.query(EpisodeCustomStill)
        .options(joinedload(EpisodeCustomStill.still_image))
        .filter(EpisodeCustomStill.media_item_id == item.id)
        .all()
    ]


@router.get("/{item_id}/episodes", response_model=EpisodeListOut)
def list_episodes(
    item_id: int,
    db: Session = Depends(get_db),
    user: User = Depends(get_current_user),
):
    """The episodes of one show and the caller's watches of them. Unpaged on
    purpose: the rows are bounded by the one show's episode count, not by the library."""
    item = _get_owned_item(item_id, user, db)
    watches = (
        db.query(EpisodeWatch)
        .filter(EpisodeWatch.media_item_id == item.id)
        .order_by(EpisodeWatch.season, EpisodeWatch.episode)
        .all()
    )
    # completed_seasons (below) compares these watches against the catalog
    ensure_seasons_synced(db, item.title_ref, {w.season for w in watches})
    rewatch_counts = _rewatch_counts(db, item.id)
    return {
        "watched": [
            {
                "season": w.season,
                "episode": w.episode,
                "rating": w.rating,
                "rewatch_count": rewatch_counts.get((w.season, w.episode), 0),
                "watched_at": w.watched_at,
                "utc_offset_minutes": w.utc_offset_minutes,
                "screen": w.screen,
                "provider_id": w.provider_id,
            }
            for w in watches
        ],
        "custom_stills": _custom_stills_out(db, item),
        "season_ratings": [
            {"season": r.season, "rating": r.rating}
            for r in db.query(SeasonRating).filter(SeasonRating.media_item_id == item.id).order_by(SeasonRating.season)
        ],
        "completed_seasons": completed_seasons(db, item),
        **_ratings_summary(item, db),
    }


@router.post("/{item_id}/rewatch", response_model=RatingsSummaryOut)
def rewatch(
    item_id: int,
    data: RewatchCreate,
    db: Session = Depends(get_db),
    user: User = Depends(get_current_user),
    utc_offset: int | None = Depends(client_utc_offset),
):
    item = _get_owned_item(item_id, user, db)
    if (data.season is None) != (data.episode is None):
        raise HTTPException(
            status_code=status.HTTP_422_UNPROCESSABLE_CONTENT,
            detail="season and episode must be given together",
        )
    # Locked before the reads below: a concurrent unmark can't leave a rewatch on an unwatched episode,
    # and an entry deleted meanwhile answers 404 (the same lock as undo_rewatch).
    _lock_entry(item, db)
    # A rewatch is by definition a *repeat* watch — it must never be the
    # mechanism that first marks something watched, or "rewatch" logs a
    # watch-through that never happened (rewatching an episode you've never
    # seen, or a whole title you haven't finished yet).
    if data.season is not None:
        watch = (
            db.query(EpisodeWatch)
            .filter(
                EpisodeWatch.media_item_id == item.id,
                EpisodeWatch.season == data.season,
                EpisodeWatch.episode == data.episode,
            )
            .first()
        )
        if watch is None:
            raise HTTPException(
                status_code=status.HTTP_422_UNPROCESSABLE_CONTENT,
                detail="Mark this episode watched before rewatching it",
            )
    elif item.status != WatchStatus.completed:
        raise HTTPException(
            status_code=status.HTTP_422_UNPROCESSABLE_CONTENT,
            detail="Mark this title as finished before rewatching it",
        )
    moment = with_inherited_place(db, item.id, _moment(data, utc_offset))
    try:
        check_rewatch_date(db, item.id, Scope(data.season, data.episode), when=moment.watched_at)
    except WatchDateError as exc:
        raise HTTPException(status_code=status.HTTP_422_UNPROCESSABLE_CONTENT, detail=str(exc)) from exc
    db.add(_watch_event(item, Scope(data.season, data.episode), moment))
    # a rewatch is a watch, but it changes no progress: no _sync_progress
    refresh_last_watched(db, item)
    db.commit()
    publish_event(user.id, "library_changed")
    after_watch(db, user.id)
    return _ratings_summary(item, db)


@router.delete("/{item_id}/rewatch", response_model=UndoRewatchOut)
def undo_rewatch(
    item_id: int,
    data: RewatchCreate,
    db: Session = Depends(get_db),
    user: User = Depends(get_current_user),
):
    """Remove the single most recent rewatch of this item/episode — the
    inverse of POST .../rewatch, one event at a time. The first watch is never
    removed here (404 when there is no rewatch); a listed event by id goes
    through DELETE .../rewatch-events/{event_id}. Lets the frontend step
    an already-rewatched episode down by one instead of jumping straight to
    fully unwatched when the user "unmarks" it. The underlying watched
    status (EpisodeWatch row) is left in place. The cache rating column
    (EpisodeWatch.rating / LibraryEntry.rating) is updated to match the
    now-latest remaining WatchEvent's rating — which may be a previous
    watch-through's rating (fallback), or None if no events remain or the
    previous event was unrated."""
    item = _get_owned_item(item_id, user, db)
    if (data.season is None) != (data.episode is None):
        raise HTTPException(
            status_code=status.HTTP_422_UNPROCESSABLE_CONTENT,
            detail="season and episode must be given together",
        )
    scope = Scope(data.season, data.episode)
    _lock_entry(item, db)  # two undos take turns: the second reads the rewatch the first left
    rewatch = latest_rewatch(db, item.id, scope)
    if rewatch is None:  # only the first watch is left (or nothing): a first watch is not undone here
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="No rewatch to undo")
    # Capture old cache rating before the delete so we can detect a real change.
    old_cache_rating = cache_rating(db, item, scope)
    db.delete(rewatch)
    db.flush()  # make the delete visible so the next query excludes the deleted event
    # Fall back to the now-latest remaining WatchEvent's rating — may be a
    # previous watch-through's rating, or None if no events remain or the
    # previous event was unrated.
    sync_rating_cache(db, item, data.season, episode=data.episode)
    reset_last_watched(db, item)
    new_rating = cache_rating(db, item, scope)
    rating_cleared = old_cache_rating != new_rating
    db.commit()
    publish_event(user.id, "library_changed")
    after_watch(db, user.id)
    return {**_ratings_summary(item, db), "rating_cleared": rating_cleared}


@dataclass(frozen=True)
class _RewatchQuery:
    """The query string of GET .../rewatch-events: the scope and the page."""

    season: Annotated[int | None, Query(ge=0)] = None
    episode: Annotated[int | None, Query(ge=0)] = None
    limit: Annotated[int, Query(ge=1, le=200)] = 200
    offset: Annotated[int, Query(ge=0)] = 0


@router.get("/{item_id}/rewatch-events", response_model=list[WatchEventOut])
def list_rewatch_events(
    item_id: int,
    query: _RewatchQuery = Depends(),
    db: Session = Depends(get_db),
    user: User = Depends(get_current_user),
):
    """Per-event detail behind the aggregate rewatch_count — newest first —
    so the frontend can show a removable history instead of only
    undo-the-latest. Bounded at 200 per scope (far beyond any realistic
    rewatch count) so a pathological account can't cause an unbounded read."""
    item = _get_owned_item(item_id, user, db)
    if (query.season is None) != (query.episode is None):
        raise HTTPException(
            status_code=status.HTTP_422_UNPROCESSABLE_CONTENT,
            detail="season and episode must be given together",
        )
    events = (
        db.query(WatchEvent)
        .filter(
            WatchEvent.media_item_id == item.id,
            WatchEvent.season == query.season,
            WatchEvent.episode == query.episode,
        )
        .order_by(WatchEvent.watched_at.desc(), WatchEvent.id.desc())
        .offset(query.offset)
        .limit(query.limit)
        .all()
    )
    return [
        {
            "id": e.id,
            "watched_at": e.watched_at,
            "rating": e.rating,
            "is_initial": bool(e.is_initial),
            "utc_offset_minutes": e.utc_offset_minutes,
            "date_origin": e.date_origin,
            "screen": e.screen,
            "provider_id": e.provider_id,
        }
        for e in events
    ]


@router.delete("/{item_id}/rewatch-events/{event_id}", response_model=RatingsSummaryOut)
def delete_rewatch_event(
    item_id: int,
    event_id: int,
    db: Session = Depends(get_db),
    user: User = Depends(get_current_user),
):
    """Remove one specific rewatch event by id, not just the most recent —
    lets the user drop a particular entry out of their rewatch history."""
    item = _get_owned_item(item_id, user, db)
    _lock_entry(item, db)  # the same entry lock as the other watch writes: the event read below is then current
    event = db.query(WatchEvent).filter(WatchEvent.id == event_id, WatchEvent.media_item_id == item.id).first()
    if event is None:
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Rewatch event not found")
    scope = Scope(event.season, event.episode)
    # Was this event the current latest for its scope? Only the latest
    # event's rating ever drives the cache column (same rule
    # update_rewatch_event_rating already follows) — a bare rewatch with no
    # rating of its own never syncs the cache in the first place, so deleting
    # some OTHER, non-latest event must not retroactively touch a cache value
    # it was never the source of.
    scope_latest = latest_event(db, item.id, scope)
    was_latest = scope_latest is not None and scope_latest.id == event.id
    db.delete(event)
    if was_latest:
        # The deleted event WAS what the cache reflected — fall back to
        # whatever remains latest now, same rule as undo_rewatch.
        sync_rating_cache(db, item, event.season, episode=event.episode)
    reset_last_watched(db, item)
    db.commit()
    publish_event(user.id, "library_changed")
    after_watch(db, user.id)
    return _ratings_summary(item, db)


@dataclass(frozen=True)
class _RewatchPath:
    """The path of one rewatch event of a library item."""

    item_id: int
    event_id: int


@router.patch("/{item_id}/watch-date", response_model=RatingsSummaryOut)
def set_watch_date(
    item_id: int,
    data: WatchDateEdit,
    db: Session = Depends(get_db),
    user: User = Depends(get_current_user),
):
    """Date the first watch of an episode (or a film's newest watch). Without season
    and episode it is a film, and a show is a 422. An episode or film not watched is a 404."""
    item = _get_owned_item(item_id, user, db)
    if (data.season is None) != (data.episode is None):
        raise HTTPException(
            status_code=status.HTTP_422_UNPROCESSABLE_CONTENT, detail="season and episode must be given together"
        )
    if data.season is None and item.media_type == MediaType.tv_show:
        raise HTTPException(
            status_code=status.HTTP_422_UNPROCESSABLE_CONTENT, detail="A show needs a season and an episode"
        )
    _lock_entry(item, db)
    moment = WatchMoment(data.watched_at, data.utc_offset_minutes, DateOrigin.edited)
    try:
        if data.season is None:
            _set_film_watch_date(db, item, moment)
        else:
            set_first_watch(db, item, Scope(data.season, data.episode), moment=moment)
    except WatchNotFound as exc:
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Not found") from exc
    except WatchDateError as exc:
        raise HTTPException(status_code=status.HTTP_422_UNPROCESSABLE_CONTENT, detail=str(exc)) from exc
    db.commit()
    publish_event(user.id, "library_changed")
    after_watch(db, user.id)
    return _ratings_summary(item, db)


def _set_film_watch_date(db: Session, item: LibraryEntry, moment: WatchMoment) -> None:
    """A film's newest watch. A completed film with no watch event gets its first one here."""
    event = newest_film_event(db, item.id)
    if event is not None:
        set_event_date(db, item, event, moment=moment)
        return
    if item.status != WatchStatus.completed:
        raise WatchNotFound("Film not watched")
    check_moment(moment, utcnow())
    db.add(_watch_event(item, ITEM_SCOPE, moment, is_initial=True))
    db.flush()
    refresh_last_watched(db, item)
    sync_rating_cache(db, item, None, episode=None)


@router.patch("/{item_id}/rewatch-events/{event_id}/date", response_model=RatingsSummaryOut)
def set_rewatch_event_date(
    item_id: int,
    event_id: int,
    data: WatchEventDateEdit,
    db: Session = Depends(get_db),
    user: User = Depends(get_current_user),
):
    """Date one watch. An initial one also dates its episode row."""
    item = _get_owned_item(item_id, user, db)
    _lock_entry(item, db)
    event = db.query(WatchEvent).filter(WatchEvent.id == event_id, WatchEvent.media_item_id == item.id).first()
    if event is None:
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Rewatch event not found")
    try:
        set_event_date(db, item, event, moment=WatchMoment(data.watched_at, data.utc_offset_minutes, DateOrigin.edited))
    except WatchDateError as exc:
        raise HTTPException(status_code=status.HTTP_422_UNPROCESSABLE_CONTENT, detail=str(exc)) from exc
    db.commit()
    publish_event(user.id, "library_changed")
    after_watch(db, user.id)
    return _ratings_summary(item, db)


def _store_picked_service(db: Session, data: WatchPlaceSet) -> None:
    """A service picked from GET /streaming/providers is stored the first time a watch names
    it, so check_service finds it; an id TMDB doesn't list stays unknown (422 there). Called
    only after the request's own refusals and 404s, so a refused request asks TMDB nothing."""
    if data.provider_id is not None:
        watch_providers.ensure_listed_provider(db, data.provider_id)


def _refuse_unmade_watch(db: Session, item: LibraryEntry, data: WatchPlaceEdit) -> None:
    """404 when the watch a place names was never made (a film's watch, or an episode's)."""
    if data.season is None:
        made = newest_film_event(db, item.id) is not None
    else:
        made = episode_watch(db, item.id, Scope(data.season, data.episode)) is not None
    if not made:
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Not found")


@router.put("/{item_id}/watch-place", response_model=RatingsSummaryOut)
def set_watch_place(
    item_id: int,
    data: WatchPlaceEdit,
    db: Session = Depends(get_db),
    user: User = Depends(get_current_user),
):
    """Where an episode's first watch (or a film's newest watch) happened. Without season and
    episode it is a film; a show needs both (422). A watch not made is a 404."""
    item = _get_owned_item(item_id, user, db)
    if (data.season is None) != (data.episode is None):
        raise HTTPException(
            status_code=status.HTTP_422_UNPROCESSABLE_CONTENT, detail="season and episode must be given together"
        )
    if data.season is None and item.media_type == MediaType.tv_show:
        raise HTTPException(
            status_code=status.HTTP_422_UNPROCESSABLE_CONTENT, detail="A show needs a season and an episode"
        )
    _lock_entry(item, db)
    _refuse_unmade_watch(db, item, data)
    _store_picked_service(db, data)
    try:
        if data.season is None:
            set_film_place(db, item, where=Placement(data.screen, data.provider_id))
        else:
            where = Placement(data.screen, data.provider_id)
            set_episode_place(db, item, Scope(data.season, data.episode), where=where)
    except WatchNotFound as exc:  # removed since the check above by a write that took no entry lock
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Not found") from exc
    except WatchPlaceError as exc:
        raise HTTPException(status_code=status.HTTP_422_UNPROCESSABLE_CONTENT, detail=str(exc)) from exc
    db.commit()
    publish_event(user.id, "library_changed")
    return _ratings_summary(item, db)


def _refuse_unmade_event(db: Session, item: LibraryEntry, event_id: int) -> None:
    """404 when the watch-through is not one of this entry's."""
    found = db.query(WatchEvent.id).filter(WatchEvent.id == event_id, WatchEvent.media_item_id == item.id).first()
    if found is None:
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Not found")


@router.put("/{item_id}/rewatch-events/{event_id}/place", response_model=RatingsSummaryOut)
def set_rewatch_event_place(
    item_id: int,
    event_id: int,
    data: WatchPlaceSet,
    db: Session = Depends(get_db),
    user: User = Depends(get_current_user),
):
    """Where one watch-through happened. Nulls clear it. Another user's or a
    missing event is a 404."""
    item = _get_owned_item(item_id, user, db)
    _lock_entry(item, db)
    _refuse_unmade_event(db, item, event_id)
    _store_picked_service(db, data)
    try:
        set_event_place(db, item, event_id, where=Placement(data.screen, data.provider_id))
    except WatchNotFound as exc:  # removed since the check above by a write that took no entry lock
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Not found") from exc
    except WatchPlaceError as exc:
        raise HTTPException(status_code=status.HTTP_422_UNPROCESSABLE_CONTENT, detail=str(exc)) from exc
    db.commit()
    publish_event(user.id, "library_changed")
    return _ratings_summary(item, db)


@router.patch("/{item_id}/rewatch-events/{event_id}", response_model=RatingsSummaryOut)
def update_rewatch_event_rating(
    data: WatchEventRatingUpdate,
    path: _RewatchPath = Depends(),
    db: Session = Depends(get_db),
    user: User = Depends(get_current_user),
):
    """Set or clear the rating for one specific watch-through.

    When the targeted event is the latest for its (season, episode) scope,
    the denormalized cache column (LibraryEntry.rating for a film-scope event,
    EpisodeWatch.rating for an episode-scope event) is updated too so the
    trigger-maintained community aggregate stays correct. Editing a non-latest
    (historical) event's rating does NOT touch the cache column or the
    aggregate — only the latest watch-through's rating drives the headline."""
    item = _get_owned_item(path.item_id, user, db)
    _lock_entry(item, db)  # an undo at the same time can't leave the cache on a removed event
    event = db.query(WatchEvent).filter(WatchEvent.id == path.event_id, WatchEvent.media_item_id == item.id).first()
    if event is None:
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Rewatch event not found")
    event.rating = data.rating
    # Check whether this event is currently the latest for its scope so we
    # know whether to propagate the new rating onto the cache column.
    scope = Scope(event.season, event.episode)
    scope_latest = latest_event(db, item.id, scope)
    if scope_latest is not None and scope_latest.id == event.id:
        # This event IS the latest — mirror the new rating onto the cache column
        # so the trigger-maintained aggregate picks up the change.
        mirror_cache_rating(db, item, scope, rating=data.rating)
    db.commit()
    # Rating doesn't affect progress counters, so _sync_progress is not called.
    publish_event(user.id, "library_changed")
    return _ratings_summary(item, db)


def _assert_not_future_episode(item: LibraryEntry, season: int, episode_number: int, *, db: Session) -> None:
    """Raise 422 if the episode's air_date is a future date.

    Only fires when the episode exists in our catalog AND has a known air_date
    that hasn't arrived yet.  Missing catalog row or NULL air_date → allowed
    (treat as possibly aired or untracked). Called only when an episode is
    marked watched, never on the unwatch path.
    """
    ep = (
        db.query(Episode)
        .filter(Episode.title_id == item.title_id, Episode.season == season, Episode.episode_number == episode_number)
        .first()
    )
    if ep is not None and ep.air_date is not None and ep.air_date > utc_today():
        raise HTTPException(
            status_code=status.HTTP_422_UNPROCESSABLE_CONTENT,
            detail=f"S{season:02d}E{episode_number:02d} has not aired yet (air date: {ep.air_date})",
        )


def _assert_no_future_episodes(item: LibraryEntry, season: int, episode_numbers: list[int], *, db: Session) -> None:
    """Batch form of `_assert_not_future_episode` for marking a whole season
    at once — one query for every episode in the batch instead of one query
    per episode (up to ~24 for a full season)."""
    future = (
        db.query(Episode)
        .filter(
            Episode.title_id == item.title_id,
            Episode.season == season,
            Episode.episode_number.in_(episode_numbers),
            Episode.air_date.isnot(None),
            Episode.air_date > utc_today(),
        )
        .order_by(Episode.episode_number)
        .first()
    )
    if future is not None:
        raise HTTPException(
            status_code=status.HTTP_422_UNPROCESSABLE_CONTENT,
            detail=f"S{season:02d}E{future.episode_number:02d} has not aired yet (air date: {future.air_date})",
        )


def _write_rating(db: Session, item: LibraryEntry, scope: Scope, *, rating: int | None) -> None:
    """Write `rating` to the latest WatchEvent for ``scope`` and keep the
    denormalized cache column in sync.

    Source of truth: WatchEvent.rating for per-watch-through history.
    Cache columns: LibraryEntry.rating (whole item) and EpisodeWatch.rating
    (one episode) — the existing triggers trg_media_items_rating and
    trg_episode_watches_rating read ONLY these cache columns, so this is the
    single write path that keeps both in sync.

    Callers must flush/commit after this returns; this function itself only
    flushes so pending inserts (e.g. a first-watch WatchEvent added just
    before the call) are visible to the query.
    """
    # Flush so any WatchEvent added in the same request (e.g. the initial-watch
    # event from set_episode) is visible to the query below without a commit
    # (autoflush=False, see database.py).
    db.flush()
    event = latest_event(db, item.id, scope)
    if event is None:
        # Defensive fallback: no WatchEvent exists yet (e.g. an item created as
        # want_to_watch being rated directly, or a TV show's item-level rating
        # set before any episode watch). Create one so rating history has a row.
        # Skip when rating is None — there's nothing meaningful to record.
        if rating is None:
            return
        db.add(
            WatchEvent(
                media_item_id=item.id,
                season=scope.season,
                episode=scope.episode,
                watched_at=utcnow(),
                rating=rating,
                is_initial=True,
            )
        )
    else:
        event.rating = rating
    mirror_cache_rating(db, item, scope, rating=rating)


def _unmark_episodes(db: Session, item: LibraryEntry, season: int, *, watches: list[EpisodeWatch]) -> None:
    """Unmarking is "this never happened" for the whole watch-through
    history, not just the watch row: a WatchEvent left behind would stack up
    with the new initial one when the episode is marked again."""
    for watch in watches:
        db.delete(watch)
    db.query(WatchEvent).filter(
        WatchEvent.media_item_id == item.id,
        WatchEvent.season == season,
        WatchEvent.episode.in_([w.episode for w in watches]),
    ).delete(synchronize_session=False)


def _moment(
    body: WatchDateSet | None, header_offset: int | None, origin: DateOrigin = DateOrigin.marked
) -> WatchMoment:
    """The moment a watch request makes: the date the body gives (refused with a
    422 when it can't be a watch), else now. The body's offset wins over the header's."""
    now = utcnow()
    if body is None or body.watched_at is None:
        return WatchMoment(now, header_offset, origin)
    offset = body.utc_offset_minutes if body.utc_offset_minutes is not None else header_offset
    moment = WatchMoment(body.watched_at, offset, DateOrigin.edited)  # a date the user gave
    try:
        check_moment(moment, now)
    except WatchDateError as exc:
        raise HTTPException(status_code=status.HTTP_422_UNPROCESSABLE_CONTENT, detail=str(exc)) from exc
    return moment


def _watch_event(item: LibraryEntry, scope: Scope, moment: WatchMoment, *, is_initial: bool = False) -> WatchEvent:
    """One WatchEvent for a watch made at `moment`."""
    return WatchEvent(
        media_item_id=item.id,
        season=scope.season,
        episode=scope.episode,
        watched_at=moment.watched_at,
        utc_offset_minutes=moment.utc_offset_minutes,
        date_origin=moment.origin,
        is_initial=True if is_initial else None,
        screen=moment.screen,
        provider_id=moment.provider_id,
    )


def _mark_episode(db: Session, item: LibraryEntry, scope: Scope, *, moment: WatchMoment) -> None:
    """Add the watch row and its initial WatchEvent, so the episode's rating
    history has a row from the first watch."""
    db.add(
        EpisodeWatch(
            media_item_id=item.id,
            season=scope.season,
            episode=scope.episode,
            watched_at=moment.watched_at,
            utc_offset_minutes=moment.utc_offset_minutes,
            date_origin=moment.origin,
            screen=moment.screen,
            provider_id=moment.provider_id,
        )
    )
    db.add(_watch_event(item, scope, moment, is_initial=True))


@dataclass(frozen=True)
class _SeasonState:
    """The season an episode write is on, and whether it was fully watched
    before the write started."""

    season: int
    was_complete: bool


def _finish_episode_write(db: Session, item: LibraryEntry, before: _SeasonState, *, rows_changed: bool) -> dict:
    """Flush, resync the entry's progress, commit, tell the user's other
    sessions, and build the reply. An unmark that removed no row leaves the
    progress alone: with no rows at all it is typed in, and a resync would reset it."""
    db.flush()
    if rows_changed:
        _sync_progress(item, db)
    db.commit()
    publish_event(item.user_id, "library_changed")
    if rows_changed:
        after_watch(db, item.user_id)
    season_completed = not before.was_complete and season_is_complete(db, item, before.season)
    return _ratings_summary(item, db) | {"season_completed": season_completed}


@router.put("/{item_id}/episodes/{season}/{episode}", response_model=RatingsSummaryOut)
def set_episode(
    data: EpisodeSet,
    path: _EpisodePath = Depends(),
    db: Session = Depends(get_db),
    user: User = Depends(get_current_user),
    utc_offset: int | None = Depends(client_utc_offset),
):
    item = _get_owned_item(path.item_id, user, db)
    season, episode = path.season, path.episode
    if data.watched:  # unmarking stays open: a film may carry watches from before this check
        _require_show(item)
    ensure_seasons_synced(db, item.title_ref, {season})
    _lock_entry(item, db)
    before = _SeasonState(season, season_is_complete(db, item, season))
    watch = (
        db.query(EpisodeWatch)
        .filter(EpisodeWatch.media_item_id == item.id, EpisodeWatch.season == season, EpisodeWatch.episode == episode)
        .first()
    )
    if data.watched:
        _assert_not_future_episode(item, season, episode, db=db)
        if watch is None:
            moment = with_inherited_place(db, item.id, _moment(data, utc_offset))
            _mark_episode(db, item, Scope(season, episode), moment=moment)
        # Route rating through _write_rating so WatchEvent.rating (the source
        # of truth for history) stays in sync with EpisodeWatch.rating (cache).
        # Called AFTER the WatchEvent insert so the helper finds it as latest.
        _write_rating(db, item, Scope(season, episode), rating=data.rating)
    elif watch is not None:
        _unmark_episodes(db, item, season, watches=[watch])
    changed = data.watched or watch is not None
    return _finish_episode_write(db, item, before, rows_changed=changed)


@router.post("/{item_id}/episodes/bulk", response_model=RatingsSummaryOut)
def bulk_episodes(
    item_id: int,
    data: EpisodeBulk,
    db: Session = Depends(get_db),
    user: User = Depends(get_current_user),
    utc_offset: int | None = Depends(client_utc_offset),
):
    item = _get_owned_item(item_id, user, db)
    if data.watched:
        _require_show(item)
    # Dedupe: a repeated episode number in the same request would otherwise
    # attempt two INSERTs against the same (media_item_id, season, episode)
    # unique constraint below (`existing` is snapshotted once, before the
    # loop, so it never reflects an earlier iteration's own uncommitted add)
    # — fuzz-discovered.
    episodes = list(dict.fromkeys(data.episodes))
    ensure_seasons_synced(db, item.title_ref, {data.season})
    _lock_entry(item, db)
    before = _SeasonState(data.season, season_is_complete(db, item, data.season))
    rows = db.query(EpisodeWatch).filter(EpisodeWatch.media_item_id == item.id, EpisodeWatch.season == data.season)
    existing = {w.episode: w for w in rows}
    if data.watched:
        _assert_no_future_episodes(item, data.season, episodes, db=db)
        moment = _moment(data, utc_offset, DateOrigin.bulk if len(episodes) > 1 else DateOrigin.marked)
        moment = with_inherited_place(db, item.id, moment)
        for ep in episodes:
            if ep not in existing:
                _mark_episode(db, item, Scope(data.season, ep), moment=moment)
        changed = True
    else:
        removed = [existing[ep] for ep in episodes if ep in existing]
        _unmark_episodes(db, item, data.season, watches=removed)
        changed = bool(removed)
    return _finish_episode_write(db, item, before, rows_changed=changed)
