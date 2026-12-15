#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/29 23:11:08.595505
Revised: 2026/12/15 10:36:49.585201

Episode catalog sync from TMDB season payloads: which seasons a show
needs fetched (announced vs stored), the episodes table write path, and
the request-time guarantee that a tracked show's seasons are present.
Fetching goes through tmdb_store.cached_tmdb, so the persistent cache
and stale fallback apply here too.
"""

import logging
import time
from datetime import UTC, datetime, timedelta

from fastapi import HTTPException
from sqlalchemy.dialects.postgresql import insert as pg_insert
from sqlalchemy.orm import Session

from ..catalog.runtime import positive_minutes
from ..models import Episode, Title, TmdbCache, utc_today
from ..upstream_fields import count_of, dict_of, dicts_of, text_of
from .tmdb_store import NO_SEASON, CacheSlot, TmdbFetch, _cache_row, _parse_date, cached_tmdb

_log = logging.getLogger(__name__)


# How long an aired season that TMDB gave no runtime for waits before it is asked
# again (item 62): a season TMDB has none for is not fetched on every pass.
RUNTIME_RETRY_DAYS = 30


def _episode_rows(season_number: int, data: dict) -> list[dict]:
    """The episodes of a season payload that have a whole episode number; a malformed
    field of one episode is left empty, and an entry without a number is skipped."""
    rows = []
    for e in dicts_of(data.get("episodes")):
        number = count_of(e.get("episode_number"))
        if number is None:
            continue
        rows.append({
            "season": season_number,
            "episode_number": number,
            "name": text_of(e.get("name"), 300),
            "air_date": _parse_date(e.get("air_date")),
            "runtime_minutes": positive_minutes(e.get("runtime")),
        })
    return rows


def sync_episodes(db: Session, title: Title, season_number: int, *, data: dict) -> None:
    """Upsert Episode rows from a raw TMDB season payload (mirrors
    sync_title_details). A concurrent sync of the same show may insert some of
    them first; upsert_episodes leaves those as they are."""
    upsert_episodes(db, title.id, _episode_rows(season_number, data))


def upsert_episodes(db: Session, title_id: int, rows: list[dict]) -> int:
    """The one write path for the episodes table. Each row is a dict with
    season, episode_number, name and air_date. Episodes already stored are
    refreshed in place; the rest go in with one INSERT ... ON CONFLICT DO
    NOTHING, so an episode a concurrent sync inserted meanwhile is left as it
    is and the rest still lands. Returns how many rows were inserted."""
    if not rows:
        return 0
    seasons = sorted({row["season"] for row in rows})
    stored = {
        (row.season, row.episode_number): row
        for row in db.query(Episode).filter(Episode.title_id == title_id, Episode.season.in_(seasons))
    }
    fresh = []
    for row in rows:
        existing = stored.get((row["season"], row["episode_number"]))
        if existing is None:
            fresh.append({"title_id": title_id, **row})
        else:
            existing.name, existing.air_date = row["name"], row["air_date"]
            # an empty answer never erases a runtime we already know
            if row.get("runtime_minutes") is not None:
                existing.runtime_minutes = row["runtime_minutes"]
    if not fresh:
        return 0
    insert = (
        pg_insert(Episode)
        .values(fresh)
        .on_conflict_do_nothing(constraint="uq_episode_key")
        .returning(Episode.season, Episode.episode_number)
    )
    inserted = db.execute(insert).all()
    if len(inserted) < len(fresh):
        _log.info("%d episode(s) of title %s were inserted by a concurrent sync", len(fresh) - len(inserted), title_id)
    return len(inserted)


def sync_show_episodes(db: Session, title: Title, deadline: float | None = None) -> None:
    """Backfill/refresh the episodes table for one tracked show, one season
    at a time, through the same persistent TMDB cache season_tmdb() uses.

    A season already fully captured (its last known episode aired in the
    past, and the show's details announce none after it) is skipped without
    contacting TMDB — only seasons that are new, unannounced, or still airing
    get fetched, so a show whose history is already synced costs nothing but
    a few indexed DB reads per request. "Aired in the past" alone isn't
    enough: TMDB often adds a season's episodes a few at a time, and between
    two of them the season would look finished and never be fetched again.

    `deadline` (a `time.monotonic()` value) bounds how long a *caller on the
    request path* lets this run: once past it, remaining seasons are left
    for the next call/periodic run instead of starting another TMDB round
    trip. Doesn't interrupt a fetch already in flight — a single stuck
    season can still run over — but stops one slow/retrying show from also
    dragging every season after it into the same request. The periodic
    background job (notifier.py) calls this with no deadline, since it isn't
    blocking anyone's HTTP response.
    """
    if title.tmdb_id is None or not title.total_seasons:
        return
    announced, announced_at = _announced_episodes(db, title)
    for season_number in range(1, title.total_seasons + 1):
        if deadline is not None and time.monotonic() > deadline:
            break
        latest = _latest_episode(db, title, season_number)
        announced_count = announced.get(season_number, 0)
        if _season_is_settled(latest, announced_count):
            if _season_needs_runtimes(db, title, season_number):
                _fetch_season(db, title, season_number, newer_than=None)
            continue
        _fetch_season(
            db, title, season_number, newer_than=announced_at if _is_behind(latest, announced_count) else None
        )
    db.commit()


def _season_needs_runtimes(db: Session, title: Title, season_number: int) -> bool:
    """Whether an aired season has no runtime stored at all and its TMDB copy is older
    than RUNTIME_RETRY_DAYS (or missing): then it is fetched again, at most that often."""
    has_runtime = (
        db.query(Episode.id)
        .filter(Episode.title_id == title.id, Episode.season == season_number, Episode.runtime_minutes.isnot(None))
        .first()
        is not None
    )
    if has_runtime:
        return False
    row = _cache_row(db, title.id, CacheSlot("season", season_number, "en"))
    return row is None or row.fetched_at < datetime.now(UTC) - timedelta(days=RUNTIME_RETRY_DAYS)


def _season_is_settled(latest: Episode | None, announced_count: int) -> bool:
    """Whether a season needs no TMDB call: its last stored episode has
    aired, and the stored episodes reach the count announced for it."""
    return (
        latest is not None
        and latest.air_date is not None
        and latest.air_date < utc_today()
        and latest.episode_number >= announced_count
    )


def _is_behind(latest: Episode | None, announced_count: int) -> bool:
    """Whether the stored episodes of a season fall short of the announced count."""
    return latest is not None and latest.episode_number < announced_count


def sync_announced_seasons(db: Session, title: Title) -> None:
    """Sync only the seasons whose announced episodes (see
    _announced_episodes) the catalog doesn't have yet. For a caller that just
    stored fresh details: a new episode reaches the catalog, and so Home's
    Watch Next, in the same pass, without a full backfill."""
    if title.tmdb_id is None:
        return
    announced, announced_at = _announced_episodes(db, title)
    for season_number, episode_number in announced.items():
        latest = _latest_episode(db, title, season_number)
        if latest is None or latest.episode_number < episode_number:
            _fetch_season(db, title, season_number, newer_than=announced_at)
    db.commit()


def _announced_episodes(db: Session, title: Title) -> tuple[dict[int, int], datetime | None]:
    """The highest episode number per season that the show's stored details
    name as last aired or next to air, and when those details were fetched.

    Compared against the highest number stored, not row by row: TMDB
    sometimes renumbers (details say S4E12 while the season lists 13-24), and
    a missing exact number would refetch such a season forever. Season 0
    (specials) is left out, as in sync_show_episodes."""
    row = db.query(TmdbCache).filter_by(title_id=title.id, kind="details", season=NO_SEASON, language="en").first()
    if row is None:
        return {}, None
    announced: dict[int, int] = {}
    for key in ("last_episode_to_air", "next_episode_to_air"):
        episode = dict_of(row.payload.get(key))
        season_number, episode_number = count_of(episode.get("season_number")), count_of(episode.get("episode_number"))
        if season_number and episode_number:
            announced[season_number] = max(episode_number, announced.get(season_number, 0))
    return announced, row.fetched_at


def _latest_episode(db: Session, title: Title, season_number: int) -> Episode | None:
    return (
        db.query(Episode)
        .filter_by(title_id=title.id, season=season_number)
        .order_by(Episode.episode_number.desc())
        .first()
    )


def _fetch_season(db: Session, title: Title, season_number: int, *, newer_than: datetime | None) -> None:
    """Fetch one season and upsert its episodes; a failed fetch is logged and
    left for the next run, so one season never stops the others."""
    try:
        fetch = TmdbFetch("season", f"/tv/{title.tmdb_id}/season/{season_number}", season_number, newer_than=newer_than)
        data = cached_tmdb(db, title.media_type, title.tmdb_id, fetch=fetch)
    except HTTPException as exc:
        _log.warning("episode sync skipped for title %s season %s: %s", title.id, season_number, exc.detail)
        return
    sync_episodes(db, title, season_number, data=data)


# How long a request waits for ensure_seasons_synced's catalog sync. Long
# enough for the few TMDB calls a typical show needs, short enough that a
# slow TMDB never holds an episode write for long; whatever isn't reached
# is picked up by the next call (already synced seasons are skipped).
_ENSURE_SYNC_BUDGET_S = 3.0


def ensure_seasons_synced(db: Session, title: Title | None, seasons: set[int]) -> None:
    """Make sure the episode catalog holds rows for each of `seasons` of
    `title`, syncing the show from TMDB when one is missing.

    The catalog is otherwise filled by the Upcoming feed and the periodic
    notifier job, so a show added moments ago has none yet. Anything that
    compares watches against the catalog (is this season fully watched?)
    calls this first, or a new show's seasons could never count as
    complete. One indexed read when the rows are already there.

    Only seasons sync_show_episodes can fetch count (1 to the show's
    `total_seasons`): specials (season 0) and a season number TMDB doesn't
    list would otherwise look missing forever and start a sync on every
    call."""
    if title is None or title.tmdb_id is None or not title.total_seasons:
        return
    syncable = {season for season in seasons if 1 <= season <= title.total_seasons}
    if not syncable:
        return
    known = {
        season
        for (season,) in db.query(Episode.season)
        .filter(Episode.title_id == title.id, Episode.season.in_(syncable))
        .distinct()
    }
    if syncable - known:
        sync_show_episodes(db, title, deadline=time.monotonic() + _ENSURE_SYNC_BUDGET_S)
