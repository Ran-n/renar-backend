#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/07/10 18:19:17.543016
Revised: 2026/11/25 09:46:44.523689

Write-through persistence for TMDB data (see TmdbCache in models.py).

Flow for every cached endpoint: serve the stored payload while it is
fresh; otherwise fetch from TMDB, persist the raw response (only for
titles that exist in our titles table — explore browsing is never
persisted), and fall back to the stale stored copy when TMDB is
unreachable. Detail payloads also sync the typed columns on Title
(overview, show_status, next_episode_air_date, ...) that the notifier,
upcoming feed and clients read directly.
"""

import logging
import time
from datetime import date, datetime, timedelta

from fastapi import HTTPException
from sqlalchemy.exc import IntegrityError
from sqlalchemy.orm import Session

from .. import site_settings as _site_settings_mod
from ..catalog.progress import refresh_title_entries
from ..catalog.titles import find_title, resolve_genres
from ..models import Episode, MediaType, Title, TmdbCache, utcnow
from .tmdb_http import BACKDROP_BASE, POSTER_BASE, TMDB_KIND, tmdb_get

_log = logging.getLogger(__name__)

NO_SEASON = -1  # TmdbCache.season for the non-season kinds (details/credits)

# app language code -> TMDB locale; unmapped codes (e.g. "eo", which TMDB
# doesn't support) fall back to no `language` param, i.e. TMDB's own default
TMDB_LOCALE = {"gl": "gl-ES", "pt": "pt-PT", "es": "es-ES"}
# the app's languages other than English, the only ones worth a cached copy
_TRANSLATED = {*TMDB_LOCALE, "eo"}


def _is_fresh(fetched_at: datetime) -> bool:
    hours = _site_settings_mod.current().tmdb_db_cache_hours
    return utcnow() - fetched_at < timedelta(hours=hours)


def _parse_date(value: str | None) -> date | None:
    if not value:
        return None
    try:
        return date.fromisoformat(value)
    except ValueError:
        _log.warning("malformed TMDB date %r", value)
        return None


def _parse_year(value: str | None) -> int | None:
    parsed = _parse_date(value)
    return parsed.year if parsed else None


def upsert_cache(db: Session, title_id: int, kind: str, season: int, payload: dict, language: str = "en") -> None:
    """Insert or refresh one cache row; race-safe via a savepoint (two
    requests can fetch the same uncached title concurrently)."""
    row = db.query(TmdbCache).filter_by(title_id=title_id, kind=kind, season=season, language=language).first()
    if row is not None:
        row.payload = payload
        row.fetched_at = utcnow()
        return
    try:
        with db.begin_nested():
            db.add(TmdbCache(title_id=title_id, kind=kind, season=season, language=language, payload=payload))
    except IntegrityError:
        # another request inserted the same key in the meantime — refresh it
        row = db.query(TmdbCache).filter_by(title_id=title_id, kind=kind, season=season, language=language).first()
        if row is None:
            _log.error(
                "tmdb_cache row (%s, %s, %s, %s) neither insertable nor findable", title_id, kind, season, language
            )
            return
        row.payload = payload
        row.fetched_at = utcnow()


def localized_titles(db: Session, title_ids: list[int], language: str) -> dict[int, str]:
    """Best-effort per-title display name in `language`, read from whatever
    TMDB detail payloads are already cached for it — never a live TMDB call,
    so this stays cheap enough to run on every list_media request. Titles
    with no cached translation for that language are simply absent from the
    returned dict; callers fall back to Title.title."""
    if not title_ids or language == "en":
        return {}
    rows = (
        db.query(TmdbCache.title_id, TmdbCache.payload)
        .filter(TmdbCache.title_id.in_(title_ids), TmdbCache.kind == "details", TmdbCache.language == language)
        .all()
    )
    out: dict[int, str] = {}
    for title_id, payload in rows:
        name = payload.get("title") or payload.get("name")
        if name:
            out[title_id] = name
    return out


def warm_title_translations(title_ids: list[int], language: str) -> None:
    """Fire-and-forget: fetch+cache `language` detail payloads for titles that
    don't have one yet, so the *next* list_media call can localize them.
    Runs in a FastAPI BackgroundTasks callback, after the response is already
    sent — never blocks the request that triggered it.

    Each title gets its own short-lived DB session, opened only for the read
    check and the write; the pooled connection is released before the TMDB
    HTTP round-trip for the *next* title, instead of one session held for the
    whole loop's worth of network calls (that starved the pool under load —
    see pool exhaustion incident 2026-07-29).

    `language` comes straight from a query parameter: one the app doesn't
    have is ignored, or any string would add a cached copy of every title.
    """
    if language not in _TRANSLATED:
        _log.info("translation warm-up ignored: unknown language %r", language)
        return
    from ..database import SessionLocal  # local import: avoids a cycle at module load

    with SessionLocal() as db:
        titles = db.query(Title).filter(Title.id.in_(title_ids), Title.tmdb_id.isnot(None)).all()
        title_infos = [(t.id, t.media_type) for t in titles if t.media_type.value in TMDB_KIND]

    for title_id, media_type in title_infos:
        with SessionLocal() as db:
            title = db.get(Title, title_id)
            if title is None:
                continue
            path = f"/{TMDB_KIND[media_type.value]}/{title.tmdb_id}"
            try:
                cached_tmdb(db, media_type, title.tmdb_id, "details", path, language=language)
            except HTTPException as exc:
                _log.warning("translation warm-up skipped for title %s (%s): %s", title_id, language, exc.detail)


def sync_title_details(db: Session, title: Title, data: dict) -> None:
    """Copy the app-relevant typed facts from a raw TMDB details payload
    onto the shared Title row (single write path for these columns)."""
    title.overview = (data.get("overview") or "").strip()[:2000] or None
    title.tagline = (data.get("tagline") or "").strip()[:500] or None
    original = (data.get("original_title") or data.get("original_name") or "").strip()[:300]
    if original:
        title.original_title = original
    external_ids = data.get("external_ids") or {}
    imdb_id = (external_ids.get("imdb_id") or data.get("imdb_id") or "").strip()
    if imdb_id:
        title.imdb_id = imdb_id
    wikidata_id = (external_ids.get("wikidata_id") or "").strip()
    if wikidata_id:
        title.wikidata_id = wikidata_id
    tmdb_tvdb_id = external_ids.get("tvdb_id")
    if tmdb_tvdb_id and tmdb_tvdb_id != title.tvdb_id:
        # tvdb_id is unique-indexed identity (also owned by the TV Time
        # import fallback, users/tvtime_import.py) — nested + caught so a
        # rare collision with another title's tvdb_id just keeps the old
        # value instead of failing the whole details sync.
        try:
            with db.begin_nested():
                title.tvdb_id = tmdb_tvdb_id
                db.flush()
        except IntegrityError:
            _log.info(
                "tvdb_id=%s from TMDB collides with another title; keeping existing tvdb_id=%s for %r",
                tmdb_tvdb_id,
                title.tvdb_id,
                title.title,
            )
    if data.get("poster_path"):
        title.poster_url = f"{POSTER_BASE}{data['poster_path']}"
    if data.get("backdrop_path"):
        title.backdrop_url = f"{BACKDROP_BASE}{data['backdrop_path']}"
    genres = [g["name"] for g in data.get("genres", []) if g.get("name")]
    if genres:
        title.genre_rows = resolve_genres(db, genres)

    if title.media_type == MediaType.film:
        release_date = data.get("release_date")
        title.year = _parse_year(release_date) or title.year
        title.runtime_minutes = data.get("runtime") or title.runtime_minutes
        title.release_date = _parse_date(release_date)
        return

    title.year = _parse_year(data.get("first_air_date")) or title.year
    run_times = data.get("episode_run_time") or []
    if run_times:
        title.runtime_minutes = round(sum(run_times) / len(run_times))
    elif (data.get("last_episode_to_air") or {}).get("runtime"):
        title.runtime_minutes = data["last_episode_to_air"]["runtime"]
    title.total_episodes = data.get("number_of_episodes") or title.total_episodes
    title.total_seasons = data.get("number_of_seasons") or title.total_seasons
    old_show_status = title.show_status
    title.show_status = (data.get("status") or "").strip()[:30] or None
    if title.show_status != old_show_status and title.id is not None:
        # ending (or reviving) changes what "caught up" means for everyone
        # tracking it — see catalog/progress.py
        refresh_title_entries(db, title)
    # Cached here so /upcoming can read a tracked show's next-episode info
    # straight off the Title row instead of hitting TMDB per title per request.
    nxt = data.get("next_episode_to_air") or {}
    title.next_episode_air_date = _parse_date(nxt.get("air_date"))
    title.next_episode_season = nxt.get("season_number")
    title.next_episode_number = nxt.get("episode_number")
    title.next_episode_name = (nxt.get("name") or "").strip()[:300] or None


def store_details(db: Session, title: Title, data: dict) -> None:
    """Persist a raw details payload: cache row + typed Title columns."""
    upsert_cache(db, title.id, "details", NO_SEASON, data)
    sync_title_details(db, title, data)


def cached_tmdb(
    db: Session,
    media_type: MediaType,
    tmdb_id: int,
    kind: str,
    path: str,
    season: int = NO_SEASON,
    language: str = "en",
    newer_than: datetime | None = None,
) -> dict:
    """Fetch a raw TMDB payload through the persistent cache.

    Fresh stored copy -> served without contacting TMDB. Stale or missing
    -> fetched (and persisted when the title is tracked). TMDB down ->
    stale copy if one exists, else the fetch error propagates.

    `newer_than`: a stored copy fetched before this moment counts as stale
    however young it is, for a caller that knows the data changed since. It
    also skips tmdb_get's in-memory copy, which is that same old data.

    `language` is a separate cache dimension: only the "en" copy syncs the
    typed Title/Episode columns (see sync_title_details/sync_episodes) —
    those stay the single English source of truth other features read.
    """
    title = find_title(db, media_type, tmdb_id, None)
    row = None
    if title is not None:
        row = db.query(TmdbCache).filter_by(title_id=title.id, kind=kind, season=season, language=language).first()
        outdated = row is not None and newer_than is not None and row.fetched_at < newer_than
        if row is not None and not outdated and _is_fresh(row.fetched_at):
            return row.payload

    locale = TMDB_LOCALE.get(language)
    params = {}
    if locale:
        params["language"] = locale
    if kind == "details":
        params["append_to_response"] = "external_ids"
    try:
        data = tmdb_get(path, params or None, cache=newer_than is None)
    except HTTPException as exc:
        if row is not None:
            _log.warning("TMDB unavailable (%s), serving stored copy of %s: %s", exc.detail, path, exc.status_code)
            return row.payload
        raise

    if title is not None:
        upsert_cache(db, title.id, kind, season, data, language=language)
        if kind == "details" and language == "en":
            sync_title_details(db, title, data)
        db.commit()
    return data


def sync_episodes(db: Session, title: Title, season_number: int, data: dict) -> None:
    """Upsert Episode rows from a raw TMDB season payload (single write
    path for the episodes table, mirroring sync_title_details). Each insert
    has its own savepoint: the background jobs and a request can sync the
    same show at once, and the loser must not lose its whole transaction."""
    for e in data.get("episodes", []):
        episode_number = e.get("episode_number")
        if episode_number is None:
            continue
        name = (e.get("name") or "").strip()[:300] or None
        air_date = _parse_date(e.get("air_date"))
        row = (
            db.query(Episode).filter_by(title_id=title.id, season=season_number, episode_number=episode_number).first()
        )
        if row is not None:
            row.name = name
            row.air_date = air_date
            continue
        try:
            with db.begin_nested():
                db.add(
                    Episode(
                        title_id=title.id,
                        season=season_number,
                        episode_number=episode_number,
                        name=name,
                        air_date=air_date,
                    )
                )
        except IntegrityError:
            _log.info(
                "episode (%s, s%se%s) already inserted by a concurrent sync", title.id, season_number, episode_number
            )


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
        behind = latest is not None and latest.episode_number < announced.get(season_number, 0)
        if latest is not None and latest.air_date is not None and latest.air_date < date.today() and not behind:
            continue
        _fetch_season(db, title, season_number, announced_at if behind else None)
    db.commit()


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
            _fetch_season(db, title, season_number, announced_at)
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
        episode = row.payload.get(key) or {}
        season_number, episode_number = episode.get("season_number"), episode.get("episode_number")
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


def _fetch_season(db: Session, title: Title, season_number: int, newer_than: datetime | None) -> None:
    """Fetch one season and upsert its episodes; a failed fetch is logged and
    left for the next run, so one season never stops the others."""
    try:
        data = cached_tmdb(
            db,
            title.media_type,
            title.tmdb_id,
            "season",
            f"/tv/{title.tmdb_id}/season/{season_number}",
            season=season_number,
            newer_than=newer_than,
        )
    except HTTPException as exc:
        _log.warning("episode sync skipped for title %s season %s: %s", title.id, season_number, exc.detail)
        return
    sync_episodes(db, title, season_number, data)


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


def refresh_title_details(db: Session, title: Title) -> None:
    """Best-effort details sync for a just-added library title: the client
    was on the detail page moments ago, so this is usually served from the
    in-memory TMDB cache. Failure only delays population, never the add."""
    if title.tmdb_id is None or title.media_type.value not in TMDB_KIND:
        return
    try:
        data = tmdb_get(
            f"/{TMDB_KIND[title.media_type.value]}/{title.tmdb_id}",
            {"append_to_response": "external_ids"},
        )
    except HTTPException as exc:
        _log.warning("details sync skipped for title %s (tmdb %s): %s", title.id, title.tmdb_id, exc.detail)
        return
    store_details(db, title, data)
