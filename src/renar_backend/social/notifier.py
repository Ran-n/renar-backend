#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/07/07 13:22:54.723786
Revised: 2026/12/15 01:11:11.789434

Background checkers: new-episode notifications, film release-date refresh,
episode history backfill, and periodic TMDB metadata resync for every
tracked title (see task_runs.py for the shared enable/interval mechanism).
"""

# File-size reason: one cohesive unit for now; splitting it is tracked as B29.

import asyncio
import logging
import time
from collections.abc import Callable, Iterator
from contextlib import contextmanager
from dataclasses import dataclass
from datetime import date, datetime, timedelta

from fastapi import HTTPException
from sqlalchemy import inspect, or_
from sqlalchemy.orm import Session

from .. import task_runs
from ..catalog.titles import TitleFill, TitleSpec, backfill_title_tmdb_id, find_title
from ..constants import ENDED_STATUSES
from ..database import SessionLocal
from ..events import publish as publish_event
from ..models import EpisodeWatch, LibraryEntry, MediaType, Notification, Title, WatchStatus, utc_today, utcnow
from ..tmdb.tmdb_episodes import sync_announced_seasons, sync_show_episodes
from ..tmdb.tmdb_http import tmdb_get
from ..tmdb.tmdb_store import DETAILS_EXTRAS, store_details

_log = logging.getLogger(__name__)

RECENT_DAYS = 7  # notify about episodes that aired in the last week
# The media types TMDB knows. A book (item 72) comes from Open Library: no
# TMDB job may ever look one up, or a book would be linked to a film.
TMDB_TYPES = (MediaType.film, MediaType.tv_show)


def tmdb_fetch_for(media_type: MediaType, *, show: Callable, film: Callable) -> Callable:
    """The TMDB fetcher for a film or a show; any other type is a bug in the caller's query."""
    match media_type:
        case MediaType.tv_show:
            return show
        case MediaType.film:
            return film
        case _:
            raise ValueError(f"no TMDB fetcher for media type {media_type!r}")


def fetch_show(tmdb_id: int) -> dict:
    return tmdb_get(f"/tv/{tmdb_id}", {"append_to_response": DETAILS_EXTRAS})


def fetch_film(tmdb_id: int) -> dict:
    return tmdb_get(f"/movie/{tmdb_id}", {"append_to_response": DETAILS_EXTRAS})


def _delink_if_dead(db: Session, title: Title, tmdb_id: int, *, exc: Exception) -> bool:
    """A 404 means TMDB permanently removed/merged this id — clear it so
    `retry_unmatched_titles` (which only looks at `tmdb_id IS NULL`) picks
    the title back up and re-resolves it, instead of the sync loops logging
    the same dead id forever (see TODO.md's "A Title whose tmdb_id
    goes permanently dead"). Any other failure (network blip, rate limit) is
    left alone — `tmdb_get` already retries those internally."""
    if isinstance(exc, HTTPException) and exc.status_code == 404:
        if title.tmdb_id != tmdb_id:
            # relinked during the scan: the 404 is for the id it had, and the new match is not dead
            _log.info("title %s was relinked during the scan; its old tmdb id %s is dead, kept", title.id, tmdb_id)
            return True
        title.tmdb_id = None
        db.commit()
        _log.warning(
            "tmdb id %s for title %s (%r) is dead on TMDB (404) — cleared for re-matching",
            tmdb_id,
            title.id,
            title.title,
        )
        return True
    return False


@contextmanager
def _one_title(db: Session, job: str, title_id: int) -> Iterator[None]:
    """Keep one title's failure to itself: a scan takes minutes, and users
    delete entries and merges delete titles while it runs."""
    try:
        yield
    except Exception:
        # first: after a failed flush the session refuses everything else
        db.rollback()
        _log.exception("%s failed for title %s", job, title_id)


def _refresh_title(db: Session, title_id: int, tmdb_id: int, *, fetch) -> tuple[Title, dict] | None:
    """Fetch a title's details and store them (tmdb_cache plus the typed Title
    columns: show_status, next_episode_air_date, ...). None when TMDB gave
    nothing or the title is gone. Commits per title, not once per scan: a
    long transaction would hold tmdb_cache row locks for every title it has
    touched so far, and can deadlock against the other background loops
    updating the same rows in a different order."""
    try:
        data = fetch(tmdb_id)
    except Exception as exc:
        title = db.get(Title, title_id, populate_existing=True)
        if title is not None and not _delink_if_dead(db, title, tmdb_id, exc=exc):
            _log.warning("TMDB fetch failed for title %s (tmdb %s): %s", title_id, tmdb_id, exc)
        return None
    title = db.get(Title, title_id, populate_existing=True)
    if title is None or title.tmdb_id != tmdb_id:
        _log.info("title %s was merged or relinked during the scan; skipped", title_id)
        return None
    store_details(db, title, data)
    db.commit()
    return title, data


@dataclass(frozen=True)
class _AiredEpisode:
    show_name: str
    season: int
    number: int
    body: str


def _recent_episode(title: Title, data: dict) -> _AiredEpisode | None:
    """The show's last aired episode, when it aired within RECENT_DAYS."""
    last = data.get("last_episode_to_air") or {}
    air_str, season, number = last.get("air_date"), last.get("season_number"), last.get("episode_number")
    if not air_str or season is None or number is None:
        return None
    try:
        air = date.fromisoformat(air_str)
    except ValueError:
        _log.warning("malformed air_date %r for title %s", air_str, title.id)
        return None
    today = utc_today()
    if air > today or air < today - timedelta(days=RECENT_DAYS):
        return None
    name = last.get("name") or f"Episode {number}"
    body = f"S{season:02d}E{number:02d} · {name} · aired {air_str}"
    return _AiredEpisode(data.get("name") or title.title, season, number, body)


@dataclass(frozen=True)
class _Known:
    """Which of a show's trackers already have the aired episode: the media items
    that watched it, and those already told about it."""

    watched: frozenset[int]
    told: frozenset[int]


def _known_for(db: Session, item_ids: list[int], aired: _AiredEpisode) -> _Known:
    """The `_Known` of every tracker of one show, from two queries for all of them."""
    if not item_ids:
        return _Known(frozenset(), frozenset())
    watched = db.query(EpisodeWatch.media_item_id).filter(
        EpisodeWatch.media_item_id.in_(item_ids),
        EpisodeWatch.season == aired.season,
        EpisodeWatch.episode == aired.number,
    )
    told = db.query(Notification.media_item_id).filter(
        Notification.media_item_id.in_(item_ids),
        Notification.kind == "new_episode",
        Notification.season == aired.season,
        Notification.episode == aired.number,
    )
    return _Known(frozenset(i for (i,) in watched), frozenset(i for (i,) in told))


def _notify(db: Session, item: LibraryEntry, aired: _AiredEpisode, *, known: _Known) -> bool:
    """Add the notification for `item`'s owner, unless they watched the
    episode or were told already (`known`). Returns whether one was added."""
    if item.id in known.watched or item.id in known.told:
        return False
    # a show the user finished has a new, unwatched episode now — resurface
    # it under "watching" so it reappears on Home instead of staying parked
    # under "completed" forever. Once, with the notification: a user who marks
    # it completed again afterwards is not overruled by the next scan.
    if item.status == WatchStatus.completed:
        item.status = WatchStatus.watching
    db.add(
        Notification(
            media_item_id=item.id,
            user_id=item.user_id,
            kind="new_episode",
            season=aired.season,
            episode=aired.number,
            title=f"New episode: {aired.show_name}",
            body=aired.body,
        )
    )
    return True


def _check_show(db: Session, title_id: int, tmdb_id: int, *, fetch) -> int:
    """Refresh one show and notify whoever tracks it; returns how many
    notifications it added."""
    refreshed = _refresh_title(db, title_id, tmdb_id, fetch=fetch)
    if refreshed is None:
        return 0
    title, data = refreshed
    sync_announced_seasons(db, title)
    aired = _recent_episode(title, data)
    if aired is None:
        return 0
    # read now, not at the start of the scan: entries come and go meanwhile
    entries = (
        db.query(LibraryEntry)
        .filter(LibraryEntry.title_id == title_id, LibraryEntry.status != WatchStatus.dropped)
        .populate_existing()
        .all()
    )
    known = _known_for(db, [item.id for item in entries], aired)
    notified = [item.user_id for item in entries if _notify(db, item, aired, known=known)]
    db.commit()
    for user_id in notified:
        publish_event(user_id, "notification_changed")
    return len(notified)


def check_new_episodes(db: Session, fetch=fetch_show) -> int:
    """Scan all tracked TV shows once; returns number of notifications created."""
    shows = (
        db.query(Title.id, Title.tmdb_id)
        .join(LibraryEntry, LibraryEntry.title_id == Title.id)
        .filter(
            Title.media_type == MediaType.tv_show,
            Title.tmdb_id.isnot(None),
            LibraryEntry.status != WatchStatus.dropped,
            # finished shows air nothing — stop polling them (a detail-page
            # visit still refreshes show_status, so revivals recover)
            or_(Title.show_status.is_(None), Title.show_status.notin_(ENDED_STATUSES)),
        )
        .distinct()
        .all()
    )
    created = 0
    for title_id, tmdb_id in shows:
        with _one_title(db, "new-episode check", title_id):
            created += _check_show(db, title_id, tmdb_id, fetch=fetch)
    return created


def check_upcoming_films(db: Session, fetch=fetch_film) -> int:
    """Refresh Title.release_date for tracked want-to-watch films whose
    release hasn't happened yet, so /upcoming can read it without hitting
    TMDB on the request path. Returns number of titles refreshed."""
    films = (
        db.query(Title.id, Title.tmdb_id)
        .join(LibraryEntry, LibraryEntry.title_id == Title.id)
        .filter(
            Title.media_type == MediaType.film,
            Title.tmdb_id.isnot(None),
            LibraryEntry.status == WatchStatus.want_to_watch,
            # already-released films have nothing left to change, and
            # /upcoming ignores them anyway once release_date is in the past
            or_(Title.release_date.is_(None), Title.release_date >= utc_today()),
        )
        .distinct()
        .all()
    )
    refreshed = 0
    for title_id, tmdb_id in films:
        with _one_title(db, "film release check", title_id):
            refreshed += _refresh_title(db, title_id, tmdb_id, fetch=fetch) is not None
    return refreshed


def sync_episode_history(db: Session) -> int:
    """Backfill the episodes table for every tracked, non-dropped show, so
    /upcoming/history is a plain DB read — no per-title TMDB round trips on
    the request path. Titles with a fully-captured history cost only a few
    indexed reads (see sync_show_episodes)."""
    titles = (
        db.query(Title)
        .join(LibraryEntry, LibraryEntry.title_id == Title.id)
        .filter(
            Title.media_type == MediaType.tv_show,
            Title.tmdb_id.isnot(None),
            LibraryEntry.status != WatchStatus.dropped,
        )
        .distinct()
        .all()
    )
    for title_id, title in [(t.id, t) for t in titles]:
        with _one_title(db, "episode history sync", title_id):
            sync_show_episodes(db, title)
    return len(titles)


def resync_tmdb_metadata(
    db: Session, fetch_show=fetch_show, fetch_film=fetch_film, *, pace_seconds: float = 0.05
) -> int:
    """Refresh poster/backdrop/details for every tracked title, no matter its
    watch status. check_new_episodes/check_upcoming_films both permanently
    stop polling a title once it's dropped/ended/released — so if TMDB later
    swaps a title's official poster, a completed or dropped title would never
    pick it up. This is the only job that revisits those too. Returns the
    number of titles successfully refreshed."""
    titles = (
        db.query(Title.id, Title.tmdb_id, Title.media_type)
        .join(LibraryEntry, LibraryEntry.title_id == Title.id)
        .filter(Title.tmdb_id.isnot(None), Title.media_type.in_(TMDB_TYPES))
        .distinct()
        .all()
    )
    refreshed = 0
    for title_id, tmdb_id, media_type in titles:
        fetch = tmdb_fetch_for(media_type, show=fetch_show, film=fetch_film)
        with _one_title(db, "TMDB resync", title_id):
            if _refresh_title(db, title_id, tmdb_id, fetch=fetch) is None:
                continue
            refreshed += 1
            if pace_seconds:  # after the commit, so no row lock is held across the pause
                time.sleep(pace_seconds)  # spread requests instead of bursting TMDB (no rate limiting in tmdb_http.py)
    return refreshed


def resync_tmdb_metadata_once() -> int:
    db = SessionLocal()
    try:
        return resync_tmdb_metadata(db)
    finally:
        db.close()


@dataclass(frozen=True)
class Matchers:
    """The TMDB lookups retry_unmatched_titles tries, replaceable in tests.
    A lookup left None is the one the TV Time importer uses.

    When a title already carries a `tvdb_id`, `find_by_tvdb` (TMDB's own
    `/find` crosswalk by TVDB id) is tried before the plain name search —
    far more reliable, and already the identity TV Time gave us. A movie
    that now resolves as a TV show is left alone — a genuine media_type
    change isn't something this can safely rewrite in place, so it's left
    for the manual "Link to catalog" relink instead."""

    search_tv: Callable | None = None
    search_movie: Callable | None = None
    find_by_tvdb: Callable | None = None

    def match(self, title: Title) -> dict | None:
        search_tv, search_movie, find_by_tvdb = self._lookups()
        if title.media_type == MediaType.tv_show:
            found = find_by_tvdb(str(title.tvdb_id)) if title.tvdb_id else None
            return found or search_tv(title.title)
        if title.media_type != MediaType.film:
            raise ValueError(f"no TMDB match for media type {title.media_type!r}")
        found, is_tv = search_movie(title.title, str(title.year) if title.year else None)
        return None if is_tv else found

    def _lookups(self) -> tuple[Callable, Callable, Callable]:
        from ..users.tvtime_import import _find_tv_by_tvdb, _search_movie, _search_tv  # avoids a load-time cycle

        return (
            self.search_tv or _search_tv,
            self.search_movie or _search_movie,
            self.find_by_tvdb or _find_tv_by_tvdb,
        )


@dataclass(frozen=True)
class Fetchers:
    """The TMDB detail fetchers for a show and for a film, replaceable in tests."""

    fetch_show: Callable = fetch_show
    fetch_film: Callable = fetch_film


def _link_match(db: Session, title_row: Title, found: dict) -> Title | None:
    """Give `title_row` the identity TMDB found and commit. Returns the Title
    that now carries it: another one when the id was already claimed
    (merge_titles, inside backfill_title_tmdb_id, folded `title_row` into
    it), None when the claim was lost to another writer."""
    tmdb_id, media_type = found["id"], title_row.media_type
    resolved_title = found.get("name" if media_type == MediaType.tv_show else "title") or title_row.title
    backfill_title_tmdb_id(db, title_row, tmdb_id, fill=TitleFill(title=resolved_title))
    resolved = title_row if not inspect(title_row).deleted else find_title(db, TitleSpec(media_type, tmdb_id=tmdb_id))
    if resolved is None or resolved.tmdb_id != tmdb_id:
        db.rollback()
        return None
    db.commit()
    return resolved


def _store_match_details(db: Session, title: Title, fetch) -> None:
    """Best-effort: identity (tmdb_id, title) is already saved, only the
    richer metadata (genres, overview, ...) is missing until the next run."""
    title_id, tmdb_id = title.id, title.tmdb_id
    try:
        store_details(db, title, fetch(tmdb_id))
        db.commit()
    except Exception as exc:
        db.rollback()
        _log.warning("TMDB details fetch failed after relinking title %s (tmdb %s): %s", title_id, tmdb_id, exc)


def retry_unmatched_titles(
    db: Session,
    matchers: Matchers | None = None,
    fetchers: Fetchers | None = None,
    *,
    pace_seconds: float = 0.05,
) -> int:
    """Re-attempt a TMDB match for every shared Title still unmatched
    (`tmdb_id` is None) — an unmatched Title otherwise only heals via the
    retry/backoff already inside `tmdb_get` (fixes a blip within one
    import), a later re-import happening to resolve it (see
    `catalog/titles.py`'s `backfill_title_tmdb_id` and
    `users/tvtime_import.py`'s raw-name-keyed reconciliation), or the show
    having a TheTVDB fallback identity already (`title_row.tvdb_id` — see
    `users/tvtime_import.py`'s TVDB fallback) — none of that helps a title
    that keeps failing on all of the above with nobody ever re-importing. A
    Title is shared across every user tracking it, so one successful match
    here fixes every affected library entry at once, not just one
    account's. `matchers` and `fetchers` are overridable for tests (see `Matchers`).
    """
    matchers = matchers or Matchers()
    fetchers = fetchers or Fetchers()
    fixed = 0
    unmatched = db.query(Title).filter(Title.tmdb_id.is_(None), Title.media_type.in_(TMDB_TYPES))
    for title_id, title_row in [(t.id, t) for t in unmatched]:
        with _one_title(db, "unmatched title retry", title_id):
            found = matchers.match(title_row)
            resolved = _link_match(db, title_row, found) if found is not None else None
            if resolved is None:
                continue
            fetch = tmdb_fetch_for(resolved.media_type, show=fetchers.fetch_show, film=fetchers.fetch_film)
            _store_match_details(db, resolved, fetch)
            fixed += 1
            if pace_seconds:
                time.sleep(pace_seconds)  # spread requests instead of bursting TMDB
    return fixed


def retry_unmatched_titles_once() -> int:
    db = SessionLocal()
    try:
        return retry_unmatched_titles(db)
    finally:
        db.close()


def sync_episode_history_once() -> int:
    db = SessionLocal()
    try:
        return sync_episode_history(db)
    finally:
        db.close()


def check_once() -> int:
    db = SessionLocal()
    try:
        return check_new_episodes(db)
    finally:
        db.close()


def check_films_once() -> int:
    db = SessionLocal()
    try:
        return check_upcoming_films(db)
    finally:
        db.close()


async def _enabled(task_key: str) -> bool:
    # task_runs reads the database whenever its cache is stale: keep that off the event loop
    return await asyncio.to_thread(task_runs.is_enabled, task_key)


async def _interval_seconds(task_key: str) -> float:
    return await asyncio.to_thread(task_runs.get_interval_minutes, task_key) * 60


async def _record(task_key: str, started: datetime, status: str, *, detail: str) -> None:
    await asyncio.to_thread(task_runs.record_run, task_key, started, status, detail=detail)


async def _episode_check_loop() -> None:
    await asyncio.sleep(15)  # let the app finish booting
    while True:
        if not await _enabled("episode_check"):
            _log.info("episode check skipped: disabled")
        else:
            started = utcnow()
            try:
                n = await asyncio.to_thread(check_once)
                _log.info("episode check done: %d new notifications", n)
                await _record("episode_check", started, "ok", detail=f"{n} new notifications")
            except Exception:
                _log.exception("episode check failed")
                await _record("episode_check", started, "error", detail="check failed, see server logs")
        await asyncio.sleep(await _interval_seconds("episode_check"))


async def _episode_history_sync_loop() -> None:
    await asyncio.sleep(15)
    while True:
        if not await _enabled("episode_history_sync"):
            _log.info("episode history sync skipped: disabled")
        else:
            started = utcnow()
            try:
                k = await asyncio.to_thread(sync_episode_history_once)
                _log.info("episode history sync done: %d shows checked", k)
                await _record("episode_history_sync", started, "ok", detail=f"{k} shows checked")
            except Exception:
                _log.exception("episode history sync failed")
                await _record("episode_history_sync", started, "error", detail="sync failed, see server logs")
        await asyncio.sleep(await _interval_seconds("episode_history_sync"))


async def _film_check_loop() -> None:
    await asyncio.sleep(15)
    while True:
        if not await _enabled("film_check"):
            _log.info("film check skipped: disabled")
        else:
            started = utcnow()
            try:
                m = await asyncio.to_thread(check_films_once)
                _log.info("film release check done: %d titles refreshed", m)
                await _record("film_check", started, "ok", detail=f"{m} titles refreshed")
            except Exception:
                _log.exception("film release check failed")
                await _record("film_check", started, "error", detail="check failed, see server logs")
        await asyncio.sleep(await _interval_seconds("film_check"))


def cleanup_unconfirmed_accounts_once() -> int:
    from ..users.email_confirmation import cleanup_unconfirmed_accounts  # local import: avoids a cycle at module load

    db = SessionLocal()
    try:
        return cleanup_unconfirmed_accounts(db)
    finally:
        db.close()


async def _email_confirmation_cleanup_loop() -> None:
    await asyncio.sleep(15)
    while True:
        if not await _enabled("email_confirmation_cleanup"):
            _log.info("email confirmation cleanup skipped: disabled")
        else:
            started = utcnow()
            try:
                n = await asyncio.to_thread(cleanup_unconfirmed_accounts_once)
                _log.info("email confirmation cleanup done: %d accounts removed", n)
                await _record("email_confirmation_cleanup", started, "ok", detail=f"{n} accounts removed")
            except Exception:
                _log.exception("email confirmation cleanup failed")
                await _record("email_confirmation_cleanup", started, "error", detail="cleanup failed, see server logs")
        await asyncio.sleep(await _interval_seconds("email_confirmation_cleanup"))


def purge_expired_deletions_once() -> int:
    from ..users import accounts  # local import: avoids a cycle at module load

    db = SessionLocal()
    try:
        return accounts.purge_expired_deletions(db)
    finally:
        db.close()


def purge_released_usernames_once() -> int:
    from ..users import accounts  # local import: avoids a cycle at module load

    db = SessionLocal()
    try:
        return accounts.purge_released_usernames(db, utcnow())
    finally:
        db.close()


def purge_expired_decisions_once() -> int:
    from ..moderation.decisions import purge_expired_decisions  # local import: avoids a cycle at module load

    db = SessionLocal()
    try:
        return purge_expired_decisions(db, utcnow())
    finally:
        db.close()


async def _try_purge(purge: Callable[[], int]) -> int | None:
    """Rows purged, None when it failed: one failing purge never skips the next."""
    try:
        return await asyncio.to_thread(purge)
    except Exception:
        _log.exception("account purge: %s failed", purge.__name__)
        return None


async def _account_purge_loop() -> None:
    await asyncio.sleep(15)
    while True:
        if not await _enabled("account_purge"):
            _log.info("account purge skipped: disabled")
        else:
            started = utcnow()
            n = await _try_purge(purge_expired_deletions_once)
            names = await _try_purge(purge_released_usernames_once)
            decisions = await _try_purge(purge_expired_decisions_once)
            if None in (n, names, decisions):
                await _record("account_purge", started, "error", detail="purge failed, see server logs")
            else:
                detail = (
                    f"{n} accounts removed, {names} released usernames forgotten, "
                    f"{decisions} moderation decisions deleted"
                )
                _log.info("account purge done: %s", detail)
                await _record("account_purge", started, "ok", detail=detail)
        await asyncio.sleep(await _interval_seconds("account_purge"))


def purge_expired_exports_once() -> int:
    from ..users.export import purge_expired_exports  # local import: avoids a cycle at module load

    db = SessionLocal()
    try:
        return purge_expired_exports(db)
    finally:
        db.close()


async def _export_cleanup_loop() -> None:
    await asyncio.sleep(15)
    while True:
        if not await _enabled("export_cleanup"):
            _log.info("export cleanup skipped: disabled")
        else:
            started = utcnow()
            try:
                n = await asyncio.to_thread(purge_expired_exports_once)
                _log.info("export cleanup done: %d exports purged", n)
                await _record("export_cleanup", started, "ok", detail=f"{n} exports purged")
            except Exception:
                _log.exception("export cleanup failed")
                await _record("export_cleanup", started, "error", detail="cleanup failed, see server logs")
        await asyncio.sleep(await _interval_seconds("export_cleanup"))


def purge_titles_once() -> tuple[int, int]:
    from ..catalog.title_gc import purge_unreferenced_titles  # local import: avoids a cycle at module load

    db = SessionLocal()
    try:
        return purge_unreferenced_titles(db)
    finally:
        db.close()


async def _title_gc_loop() -> None:
    await asyncio.sleep(15)
    while True:
        if not await _enabled("title_gc"):
            _log.info("title cleanup skipped: disabled")
        else:
            started = utcnow()
            try:
                titles, people = await asyncio.to_thread(purge_titles_once)
                _log.info("title cleanup done: %d titles, %d people deleted", titles, people)
                detail = f"{titles} titles and {people} people deleted"
                await _record("title_gc", started, "ok", detail=detail)
            except Exception:
                _log.exception("title cleanup failed")
                await _record("title_gc", started, "error", detail="cleanup failed, see server logs")
        await asyncio.sleep(await _interval_seconds("title_gc"))


async def _tmdb_metadata_resync_loop() -> None:
    await asyncio.sleep(15)
    while True:
        if not await _enabled("tmdb_metadata_resync"):
            _log.info("TMDB metadata resync skipped: disabled")
        else:
            started = utcnow()
            try:
                n = await asyncio.to_thread(resync_tmdb_metadata_once)
                _log.info("TMDB metadata resync done: %d titles refreshed", n)
                await _record("tmdb_metadata_resync", started, "ok", detail=f"{n} titles refreshed")
            except Exception:
                _log.exception("TMDB metadata resync failed")
                await _record("tmdb_metadata_resync", started, "error", detail="resync failed, see server logs")
        await asyncio.sleep(await _interval_seconds("tmdb_metadata_resync"))


async def _unmatched_title_retry_loop() -> None:
    await asyncio.sleep(15)
    while True:
        if not await _enabled("unmatched_title_retry"):
            _log.info("unmatched title retry skipped: disabled")
        else:
            started = utcnow()
            try:
                n = await asyncio.to_thread(retry_unmatched_titles_once)
                _log.info("unmatched title retry done: %d titles fixed", n)
                await _record("unmatched_title_retry", started, "ok", detail=f"{n} titles fixed")
            except Exception:
                _log.exception("unmatched title retry failed")
                await _record("unmatched_title_retry", started, "error", detail="retry failed, see server logs")
        await asyncio.sleep(await _interval_seconds("unmatched_title_retry"))


def start_periodic_tasks() -> list[asyncio.Task]:
    """Launch the independent per-task loops (nine here, plus the books'
    in books_periodic.py); each is paused/rescheduled without affecting the
    others (see task_runs.py / admin Periodic Tasks page)."""
    from ..books_periodic import start_book_tasks  # books_periodic reaches the catalog this module loads with

    return [
        *start_book_tasks(),
        asyncio.create_task(_episode_check_loop()),
        asyncio.create_task(_episode_history_sync_loop()),
        asyncio.create_task(_film_check_loop()),
        asyncio.create_task(_tmdb_metadata_resync_loop()),
        asyncio.create_task(_unmatched_title_retry_loop()),
        asyncio.create_task(_email_confirmation_cleanup_loop()),
        asyncio.create_task(_export_cleanup_loop()),
        asyncio.create_task(_title_gc_loop()),
        asyncio.create_task(_account_purge_loop()),
    ]
