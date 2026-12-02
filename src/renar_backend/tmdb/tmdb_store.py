#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/07/10 18:19:17.543016
Revised: 2026/12/01 10:28:28.650934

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
from dataclasses import dataclass
from datetime import date, datetime, timedelta

from fastapi import HTTPException
from sqlalchemy import func
from sqlalchemy.exc import IntegrityError
from sqlalchemy.orm import Session

from .. import site_settings as _site_settings_mod
from ..catalog.progress import refresh_title_entries
from ..catalog.titles import TitleSpec, find_title, resolve_genres
from ..models import MediaType, Title, TmdbCache, utcnow
from .title_facts import sync_title_facts
from .title_people import sync_title_people
from .tmdb_http import BACKDROP_BASE, POSTER_BASE, TMDB_KIND, tmdb_get, tmdb_get_uncached

_log = logging.getLogger(__name__)

NO_SEASON = -1  # TmdbCache.season for the non-season kinds (details/credits)
# One details request brings the details, their external ids and the credits (item 65);
# the credits are stored as their own cache row, so the request also serves the credits page.
DETAILS_EXTRAS = "external_ids,credits"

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


@dataclass(frozen=True)
class CacheSlot:
    """Which cached TMDB payload a row holds: its kind, its season (NO_SEASON
    when none) and its language."""

    kind: str
    season: int = NO_SEASON
    language: str = "en"


def upsert_cache(db: Session, title_id: int, slot: CacheSlot, payload: dict) -> None:
    """Insert or refresh one cache row; race-safe via a savepoint (two
    requests can fetch the same uncached title concurrently)."""
    row = _cache_row(db, title_id, slot)
    if row is not None:
        row.payload = payload
        row.fetched_at = utcnow()
        return
    try:
        with db.begin_nested():
            db.add(
                TmdbCache(
                    title_id=title_id, kind=slot.kind, season=slot.season, language=slot.language, payload=payload
                )
            )
    except IntegrityError:
        # another request inserted the same key in the meantime — refresh it
        row = _cache_row(db, title_id, slot)
        if row is None:
            _log.error(
                "tmdb_cache row (%s, %s, %s, %s) neither insertable nor findable",
                title_id,
                slot.kind,
                slot.season,
                slot.language,
            )
            return
        row.payload = payload
        row.fetched_at = utcnow()


def _cache_row(db: Session, title_id: int, slot: CacheSlot) -> TmdbCache | None:
    return (
        db.query(TmdbCache)
        .filter_by(title_id=title_id, kind=slot.kind, season=slot.season, language=slot.language)
        .first()
    )


def localized_titles(db: Session, title_ids: list[int], language: str) -> dict[int, str]:
    """Best-effort per-title display name in `language`, read from whatever
    TMDB detail payloads are already cached for it — never a live TMDB call,
    so this stays cheap enough to run on every list_media request. Titles
    with no cached translation for that language are simply absent from the
    returned dict; callers fall back to Title.title."""
    if not title_ids or language == "en":
        return {}
    # Only the name leaves the database, never the whole details payload.
    # The same fallback as before: "title", then "name" when that is empty.
    name = func.coalesce(
        func.nullif(TmdbCache.payload["title"].astext, ""),
        func.nullif(TmdbCache.payload["name"].astext, ""),
    )
    rows = (
        db.query(TmdbCache.title_id, name)
        .filter(TmdbCache.title_id.in_(title_ids), TmdbCache.kind == "details", TmdbCache.language == language)
        .all()
    )
    return {title_id: text for title_id, text in rows if text}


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
                cached_tmdb(db, media_type, title.tmdb_id, TmdbFetch("details", path, language=language))
            except HTTPException as exc:
                _log.warning("translation warm-up skipped for title %s (%s): %s", title_id, language, exc.detail)


def _sync_identity(db: Session, title: Title, data: dict) -> None:
    """The names, ids, artwork and genres of a details payload."""
    _sync_text(title, data)
    _sync_external_ids(db, title, data)
    _sync_artwork(title, data)
    genres = [g["name"] for g in data.get("genres", []) if g.get("name")]
    if genres:
        title.genre_rows = resolve_genres(db, genres)


def _sync_text(title: Title, data: dict) -> None:
    title.overview = (data.get("overview") or "").strip()[:2000] or None
    title.tagline = (data.get("tagline") or "").strip()[:500] or None
    original = (data.get("original_title") or data.get("original_name") or "").strip()[:300]
    if original:
        title.original_title = original


def _sync_external_ids(db: Session, title: Title, data: dict) -> None:
    external_ids = data.get("external_ids") or {}
    imdb_id = (external_ids.get("imdb_id") or data.get("imdb_id") or "").strip()
    if imdb_id:
        title.imdb_id = imdb_id
    wikidata_id = (external_ids.get("wikidata_id") or "").strip()
    if wikidata_id:
        title.wikidata_id = wikidata_id
    _sync_tvdb_id(db, title, external_ids.get("tvdb_id"))


def _sync_artwork(title: Title, data: dict) -> None:
    if data.get("poster_path"):
        title.poster_url = f"{POSTER_BASE}{data['poster_path']}"
    if data.get("backdrop_path"):
        title.backdrop_url = f"{BACKDROP_BASE}{data['backdrop_path']}"


def _sync_tvdb_id(db: Session, title: Title, tmdb_tvdb_id: int | None) -> None:
    if not tmdb_tvdb_id or tmdb_tvdb_id == title.tvdb_id:
        return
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


def _sync_film_facts(db: Session, title: Title, data: dict) -> None:
    release_date = data.get("release_date")
    title.year = _parse_year(release_date) or title.year
    title.runtime_minutes = data.get("runtime") or title.runtime_minutes
    title.release_date = _parse_date(release_date)


def _sync_show_facts(db: Session, title: Title, data: dict) -> None:
    title.year = _parse_year(data.get("first_air_date")) or title.year
    _sync_show_runtime(title, data)
    title.total_episodes = data.get("number_of_episodes") or title.total_episodes
    title.total_seasons = data.get("number_of_seasons") or title.total_seasons
    _sync_show_status(db, title, data)
    _sync_next_episode(title, data)


def _sync_show_runtime(title: Title, data: dict) -> None:
    run_times = data.get("episode_run_time") or []
    if run_times:
        title.runtime_minutes = round(sum(run_times) / len(run_times))
    elif (data.get("last_episode_to_air") or {}).get("runtime"):
        title.runtime_minutes = data["last_episode_to_air"]["runtime"]


def _sync_show_status(db: Session, title: Title, data: dict) -> None:
    old_show_status = title.show_status
    title.show_status = (data.get("status") or "").strip()[:30] or None
    if title.show_status != old_show_status and title.id is not None:
        # ending (or reviving) changes what "caught up" means for everyone
        # tracking it — see catalog/progress.py
        refresh_title_entries(db, title)


def _sync_next_episode(title: Title, data: dict) -> None:
    # Cached here so /upcoming can read a tracked show's next-episode info
    # straight off the Title row instead of hitting TMDB per title per request.
    nxt = data.get("next_episode_to_air") or {}
    title.next_episode_air_date = _parse_date(nxt.get("air_date"))
    title.next_episode_season = nxt.get("season_number")
    title.next_episode_number = nxt.get("episode_number")
    title.next_episode_name = (nxt.get("name") or "").strip()[:300] or None


def sync_title_details(db: Session, title: Title, data: dict) -> None:
    """Copy the app-relevant typed facts from a raw TMDB details payload
    onto the shared Title row (single write path for these columns)."""
    _sync_identity(db, title, data)
    if title.media_type == MediaType.film:
        _sync_film_facts(db, title, data)
    else:
        _sync_show_facts(db, title, data)
    sync_title_facts(db, title, data)


def split_credits(data: dict) -> tuple[dict, dict | None]:
    """A details payload without its `credits` part, and that part (None when TMDB sent none)."""
    credits = data.get("credits")
    details = {key: value for key, value in data.items() if key != "credits"}
    return details, credits if isinstance(credits, dict) else None


def _store_details_parts(db: Session, title: Title, details: dict, credits: dict | None, language: str) -> None:
    """Cache the details (and the credits, when there are any) and sync the typed columns and
    people. The typed columns and people follow the English copy only."""
    upsert_cache(db, title.id, CacheSlot("details", NO_SEASON, language), details)
    if credits is not None:
        upsert_cache(db, title.id, CacheSlot("credits", NO_SEASON, language), credits)
    if language == "en":
        sync_title_details(db, title, details)
        sync_title_people(db, title, details, credits)


def store_details(db: Session, title: Title, data: dict) -> None:
    """Persist a raw details payload (credits included): cache rows, typed Title columns, people."""
    details, credits = split_credits(data)
    _store_details_parts(db, title, details, credits, "en")


@dataclass(frozen=True)
class TmdbFetch:
    """One TMDB payload wanted through the cache: its kind, the TMDB path, and
    its cache slot. `newer_than`: a stored copy fetched before this moment
    counts as stale however young it is, for a caller that knows the data
    changed since."""

    kind: str
    path: str
    season: int = NO_SEASON
    language: str = "en"
    newer_than: datetime | None = None


def cached_tmdb(db: Session, media_type: MediaType, tmdb_id: int, fetch: TmdbFetch) -> dict:
    """Fetch a raw TMDB payload through the persistent cache.

    Fresh stored copy -> served without contacting TMDB. Stale or missing
    -> fetched (and persisted when the title is tracked). TMDB down ->
    stale copy if one exists, else the fetch error propagates.

    It also skips tmdb_get's in-memory copy when `newer_than` is set, which
    is that same old data.

    `language` is a separate cache dimension: only the "en" copy syncs the
    typed Title/Episode columns (see sync_title_details and
    tmdb_episodes.sync_episodes) — those stay the single English source of
    truth other features read.
    """
    title = find_title(db, TitleSpec(media_type, tmdb_id=tmdb_id))
    slot = CacheSlot(fetch.kind, fetch.season, fetch.language)
    row = _cache_row(db, title.id, slot) if title is not None else None
    if row is not None and _is_usable(row, fetch.newer_than):
        return row.payload
    try:
        data = _request_payload(fetch)
    except HTTPException as exc:
        if row is not None:
            _log.warning(
                "TMDB unavailable (%s), serving stored copy of %s: %s", exc.detail, fetch.path, exc.status_code
            )
            return row.payload
        raise
    if title is not None:
        _persist_payload(db, title, fetch, data)
    return split_credits(data)[0] if fetch.kind == "details" else data


def _is_usable(row: TmdbCache, newer_than: datetime | None) -> bool:
    """A stored copy is served while it is fresh and not older than `newer_than`."""
    outdated = newer_than is not None and row.fetched_at < newer_than
    return not outdated and _is_fresh(row.fetched_at)


def _request_payload(fetch: TmdbFetch) -> dict:
    params = {}
    locale = TMDB_LOCALE.get(fetch.language)
    if locale:
        params["language"] = locale
    if fetch.kind == "details":
        params["append_to_response"] = DETAILS_EXTRAS
    request = tmdb_get if fetch.newer_than is None else tmdb_get_uncached
    return request(fetch.path, params or None)


def _persist_payload(db: Session, title: Title, fetch: TmdbFetch, data: dict) -> None:
    if fetch.kind == "details":
        details, credits = split_credits(data)
        _store_details_parts(db, title, details, credits, fetch.language)
    else:
        upsert_cache(db, title.id, CacheSlot(fetch.kind, fetch.season, fetch.language), data)
    db.commit()


def refresh_title_details(db: Session, title: Title) -> None:
    """Best-effort details sync for a just-added library title: the client
    was on the detail page moments ago, so this is usually served from the
    in-memory TMDB cache. Failure only delays population, never the add."""
    if title.tmdb_id is None or title.media_type.value not in TMDB_KIND:
        return
    try:
        data = tmdb_get(
            f"/{TMDB_KIND[title.media_type.value]}/{title.tmdb_id}",
            {"append_to_response": DETAILS_EXTRAS},
        )
    except HTTPException as exc:
        _log.warning("details sync skipped for title %s (tmdb %s): %s", title.id, title.tmdb_id, exc.detail)
        return
    store_details(db, title, data)
