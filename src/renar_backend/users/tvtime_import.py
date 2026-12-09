#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/07/07 13:25:15.146587
Revised: 2026/12/09 00:38:11.144063

Import a TV Time GDPR export zip: shows, episode history, movies, favorites.
One of several importers registered in routers/imports.py's dispatch table
(see that module's docstring) — this one is the heaviest, since matching
each row against TMDB means real outbound network calls, unlike a Renar
export where every row already carries its own tmdb_id.

The zip contains gdpr-data/*.csv. Relevant files:
  user_tv_show_data.csv        one row per show: name, TVDB id, favorite flag
  followed_tv_show.csv         active/archived flags per show
  user_show_special_status.csv 'for_later' watchlist entries
  tv_show_rate.csv             show ratings
  tracking-prod-records-v2.csv per-episode watch events (season/episode/date)
  tracking-prod-records.csv    movie follow/towatch/watch events
  show_comment.csv             this user's own show-level comments
  episode_comment.csv          this user's own episode-level comments
  comments-prod-comments.csv   this user's own movie comments (type=comment/reply rows only)
  rewatched_episode.csv        per-episode rewatch counts ("cpt")
  lists-prod-lists.csv         user-created custom list definitions and items (type="list" rows
                               only; a separate junk row with s_key="collection"/blank type is
                               skipped — see _parse_list_objects for the objects column format)

Shows are matched to TMDB via TVDB id (/find), movies via name+year search.
If the TVDB-id lookup misses (TMDB has no crosswalk entry for that id — common
even for well-known shows) and a TVDB_API_KEY is configured, we ask TheTVDB
for the show's name/aliases and retry a TMDB title search with each; if that
still comes up empty too, we fall back to a plain TMDB title search on the
name TV Time gave us. If *none* of that resolves a TMDB match at all (a
genuine TMDB outage, or a title TMDB simply doesn't carry) and TVDB_API_KEY
is configured, the show is tracked under TheTVDB's own id instead — see
_match_show's docstring and docs/design-decisions.md — so it still gets a
poster and episode tracking rather than sitting fully blank; tmdb_id always
supersedes this the moment it resolves (catalog/titles.py's
backfill_title_tmdb_id).
Runs in a background thread; progress is polled via GET /import/status.
"""

# File-size reason: one import pipeline; splitting it by stage is tracked as B26.

import difflib
import logging
import re
import threading
import zipfile
from collections import Counter
from collections.abc import Callable
from concurrent.futures import ThreadPoolExecutor, as_completed
from dataclasses import dataclass
from datetime import UTC, datetime
from typing import NamedTuple

from sqlalchemy import inspect
from sqlalchemy.exc import IntegrityError
from sqlalchemy.orm import Session, object_session

from ..catalog.progress import caught_up_status, regular_episode_count
from ..catalog.status_history import date_latest_status
from ..catalog.titles import (
    TitleFill,
    TitleSpec,
    backfill_title_tmdb_id,
    backfill_title_tvdb_id,
    find_or_create_title,
    find_title,
)
from ..catalog.watch_dates import refresh_last_watched
from ..catalog.watch_next import restamp_last_watched
from ..database import SessionLocal
from ..list_locks import lock_list_for_add
from ..models import (
    Comment,
    DateOrigin,
    EpisodeWatch,
    LibraryEntry,
    List,
    ListItem,
    MediaType,
    Title,
    WatchEvent,
    WatchStatus,
    normalize_title_key,
)
from ..schemas.lists import MAX_ITEMS_PER_LIST
from ..tmdb.tmdb_http import POSTER_BASE, tmdb_get
from ..tvdb.tvdb_store import (
    fetch_series_episodes,
    fetch_series_extended,
    series_names,
    series_summary,
    sync_tvdb_episodes,
)
from . import import_jobs, import_progress
from .import_limits import (
    MAX_EPISODE_REWATCHES,
    MAX_IMPORT_REWATCHES,
    ImportRefusedError,
    comment_text,
    episode_cell,
    log_dropped,
    number_cell,
    open_zip,
)
from .tvtime_export import open_export, read_csv

_log = logging.getLogger(__name__)

KIND = "tvtime"
LABEL = "TV Time"

# Matching a show/movie against TMDB is the slow part of an import (network
# round trips), so each row's match + insert runs as one worker task. Postgres
# handles the concurrent writes fine; the DB's unique constraints are the
# authority on dedupe races (see _upsert_library_entry).
MATCH_WORKERS = 8

# Each upload is processed on its own thread — with no cap, N users importing
# at once could each hold a TMDB-matching worker pool simultaneously. This
# bounds concurrent runs of THIS importer specifically; other registered
# importers (routers/imports.py) have their own, independent budget.
MAX_CONCURRENT_IMPORTS = 3
_slots = threading.Semaphore(MAX_CONCURRENT_IMPORTS)

_progress: dict[int, dict] = {}
# Guards per-user running state so concurrent POST /import requests for the
# same user can't both slip through the is_running check (which reads
# _progress) before either calls start_job (which writes _progress).
_user_lock = threading.Lock()
_active_users: set[int] = set()


def detect(data: bytes) -> bool:
    """A TV Time export is a zip containing gdpr-data/*.csv; this is its most
    distinctive member name, present in every export TV Time produces."""
    try:
        names = open_zip(data).namelist()
    except zipfile.BadZipFile:
        return False
    except Exception:
        # zipfile raises more than BadZipFile (NotImplementedError, ...) for
        # a damaged or hostile archive
        _log.info("upload is not a readable zip archive", exc_info=True)
        return False
    return any(n.endswith("user_tv_show_data.csv") for n in names)


def progress(user_id: int) -> dict | None:
    return _progress.get(user_id)


def is_running(user_id: int) -> bool:
    live = _progress.get(user_id)
    return bool(live and not live.get("finished", True))


def try_start_job(user_id: int) -> bool:
    """Atomically claim the running slot for user_id.

    Returns True if this call successfully started the job (caller should
    proceed to launch the background thread). Returns False if another import
    is already in flight for this user (concurrent-submit race guard — caller
    must release the importer slot and raise 409).
    """
    with _user_lock:
        if user_id in _active_users:
            return False
        _active_users.add(user_id)
    try:
        start_job(user_id)
    except BaseException:
        # the job never started: give the claim back, or the user is locked out until restart
        finish_user(user_id)
        raise
    return True


def finish_user(user_id: int) -> None:
    """Release the per-user running slot (call from the background thread's
    finally block so a subsequent import request can proceed)."""
    with _user_lock:
        _active_users.discard(user_id)


def start_job(user_id: int) -> None:
    # every new run is the moment to forget long-finished ones (see
    # import_progress.py): no timer needed, and the dict stays small
    import_progress.prune_finished(_progress)
    _progress[user_id] = {"stage": "Starting", "done": 0, "total": 0, "finished": False, "error": None, "summary": None}
    _mark_job_started(user_id)


def acquire_slot() -> bool:
    return _slots.acquire(blocking=False)


def release_slot() -> None:
    _slots.release()


def _set(user_id: int, **kw):
    import_progress.update(_progress, user_id, **kw)


def _mark_job_started(user_id: int) -> None:
    import_jobs.write_job(KIND, user_id, finished=False, error=None, summary=None)


def _mark_job_finished(user_id: int, error: str | None, summary: dict) -> None:
    import_jobs.write_job(KIND, user_id, finished=True, error=error, summary=summary)


def _parse_dt(value: str | None) -> datetime | None:
    if not value:
        return None
    try:
        return datetime.strptime(value.strip(), "%Y-%m-%d %H:%M:%S").replace(tzinfo=UTC)
    except ValueError:
        return None


def _find_tv_by_tvdb(tvdb_id: str) -> dict | None:
    try:
        data = tmdb_get(f"/find/{tvdb_id}", {"external_source": "tvdb_id"})
        results = data.get("tv_results") or []
        return results[0] if results else None
    except Exception:
        _log.warning("TMDB /find lookup failed for tvdb_id=%s", tvdb_id, exc_info=True)
        return None


# TV Time disambiguates same-named shows by appending a trailing year, either
# bare ("Shogun 1980") or parenthesized ("Shogun (1980)") — TMDB's /search/tv
# matches on title text, so a literal year suffix in the query routinely
# returns zero results even though the show exists under its plain title.
_TRAILING_YEAR_RE = re.compile(r"^(?P<base>.+\S)\s*\(?(?P<year>19\d{2}|20\d{2})\)?$")


def _split_trailing_year(name: str) -> tuple[str, str | None]:
    m = _TRAILING_YEAR_RE.match(name.strip())
    if not m:
        return name, None
    return m.group("base").strip(), m.group("year")


# CJK scripts have no real word-boundary spaces of their own — a stray space
# introduced by the export (observed on Japanese titles, e.g. TV Time's
# "ドラゴンボール超スーパー ヒーロー" vs TMDB's "ドラゴンボール超 スーパーヒーロー")
# is enough to turn an otherwise-correct query into zero results, since TMDB's
# search tokenizes on whitespace. Only applied when CJK characters are
# present — stripping spaces from a Latin title would just break it further.
_CJK_RE = re.compile(r"[぀-ヿ㐀-䶿一-鿿豈-﫿]")


def _cjk_space_stripped(name: str) -> str | None:
    if " " in name and _CJK_RE.search(name):
        return name.replace(" ", "")
    return None


# Last-resort fallback for near-miss export data — a typo or a wrong-script
# letter substitution (e.g. TV Time exporting "طعم كيلاس" for what TMDB
# stores as "طعم گيلاس", or "O Corpo Oberto" for "O Corpo Aberto") — that
# TMDB's own search won't surface at all under the exact string, since it
# does no fuzzy matching server-side. Dropping the last word broadens the
# query enough to surface a candidate pool; a high similarity threshold on
# the result is what keeps this from silently attaching the wrong title to
# someone's library — a bad guess here is worse than leaving it unmatched.
_FUZZY_THRESHOLD = 0.8
_FUZZY_MAX_TRIMS = 2


def _fuzzy_ratio(a: str, b: str) -> float:
    return difflib.SequenceMatcher(None, a.strip().casefold(), b.strip().casefold()).ratio()


def _fuzzy_search(name: str, kind: str) -> dict | None:
    return _best_fuzzy_match(name, kind, _fuzzy_candidates(name, kind))


def _fuzzy_candidates(name: str, kind: str) -> dict[int, dict]:
    """TMDB results for the name with its last word dropped, up to the trim limit, by id."""
    query = name
    candidates: dict[int, dict] = {}
    for _ in range(_FUZZY_MAX_TRIMS):
        query, _, last_word = query.rpartition(" ")
        if not query or not last_word or len(query) < 3:
            break
        try:
            data = tmdb_get(f"/search/{kind}", {"query": query, "include_adult": "false"})
        except Exception:
            _log.warning("TMDB fuzzy %s search failed for %r", kind, query, exc_info=True)
            continue
        for r in data.get("results") or []:
            candidates[r["id"]] = r
    return candidates


def _best_fuzzy_match(name: str, kind: str, candidates: dict[int, dict]) -> dict | None:
    title_field, orig_field = ("title", "original_title") if kind == "movie" else ("name", "original_name")
    best, best_score = None, 0.0
    for r in candidates.values():
        score = max(_fuzzy_ratio(name, r.get(title_field) or ""), _fuzzy_ratio(name, r.get(orig_field) or ""))
        if score > best_score:
            best, best_score = r, score
    return best if best_score >= _FUZZY_THRESHOLD else None


def _search_tv(name: str) -> dict | None:
    base_name, year = _split_trailing_year(name)
    try:
        results = _tv_search_results(name, base_name, year)
        if results:
            return results[0]
        return _fuzzy_search(name, "tv")
    except Exception:
        _log.warning("TMDB tv search failed for %r", name, exc_info=True)
        return None


def _tv_search_results(name: str, base_name: str, year: str | None) -> list[dict]:
    """The first non-empty TMDB TV search among the query variants, in order:
    the title with the year constraint, the bare title, the verbatim name, and
    the CJK space-stripped name."""
    first: dict = {"query": base_name, "include_adult": "false"}
    if year:
        first["first_air_date_year"] = year
    attempts = [first]
    if year:
        attempts.append({"query": base_name, "include_adult": "false"})  # retry without the year constraint
    if base_name != name:
        attempts.append({"query": name, "include_adult": "false"})  # last resort: the verbatim query
    stripped = _cjk_space_stripped(name)
    if stripped:
        attempts.append({"query": stripped, "include_adult": "false"})
    for params in attempts:
        results = tmdb_get("/search/tv", params).get("results") or []
        if results:
            return results
    return []


def _find_tv_via_tvdb_fallback(tvdb_id: str) -> dict | None:
    """Retry a TMDB search using TVDB's own name + aliases for this series —
    catches a TMDB search miss caused by TV Time's name differing from
    TMDB's (translations, punctuation), as long as TMDB has the show under
    *some* name. Falls to _match_show's TVDB-as-identity fallback below
    when even this comes up empty."""
    extended = fetch_series_extended(tvdb_id)
    if not extended:
        return None
    for candidate in series_names(extended):
        found = _search_tv(candidate)
        if found:
            return found
    return None


def _match_show(tvdb_id: str, name: str) -> tuple[dict | None, dict, dict | None]:
    """Resolve one show to TMDB (preferred) and fetch its details, falling
    back to TheTVDB's own data when TMDB has no match at all. Network-only,
    no DB access.

    Returns (tmdb_found, details, tvdb_fallback). `tvdb_fallback` — a
    summary dict plus an "episodes" list, from tvdb_store.series_summary/
    fetch_series_episodes — is only non-None when tmdb_found is None *and*
    TheTVDB has the series: previously, a TMDB outage (or a title TMDB
    simply doesn't carry) left the row fully unmatched — no poster, no
    episodes — even though TV Time supplies a TVDB id for every show and
    TheTVDB very often already has it. See docs/design-decisions.md.
    """
    if not name:
        return None, {}, None
    found = _find_tv_by_tvdb(tvdb_id) or _find_tv_via_tvdb_fallback(tvdb_id) or _search_tv(name)
    if found:
        return found, _tmdb_show_details(found["id"]), None
    return None, {}, _tvdb_fallback_summary(tvdb_id)


def _tmdb_show_details(tmdb_id: int) -> dict:
    try:
        raw = tmdb_get(f"/tv/{tmdb_id}")
        run_times = raw.get("episode_run_time") or []
        return {
            "runtime_minutes": round(sum(run_times) / len(run_times))
            if run_times
            else (raw.get("last_episode_to_air") or {}).get("runtime"),
            "total_episodes": raw.get("number_of_episodes"),
            "genres": [g["name"] for g in raw.get("genres", [])],
            "poster_url": f"{POSTER_BASE}{raw['poster_path']}" if raw.get("poster_path") else None,
        }
    except Exception:
        _log.warning("TMDB details fetch failed for tmdb_id=%s", tmdb_id, exc_info=True)
        return {}


def _tvdb_fallback_summary(tvdb_id: str) -> dict | None:
    """TheTVDB's summary of a series with its episodes, or None when there is
    no id, no extended record, or no name to show."""
    if not tvdb_id:
        return None
    extended = fetch_series_extended(tvdb_id)
    if not extended:
        return None
    summary = series_summary(tvdb_id, extended)
    if not summary.get("name"):
        return None
    episodes = fetch_series_episodes(tvdb_id)
    summary["episodes"] = episodes
    summary["total_episodes"] = len(episodes) or None
    summary["total_seasons"] = max((e["season"] for e in episodes), default=None)
    return summary


def _movie_search_results(name: str, year: str | None) -> list[dict]:
    params: dict = {"query": name, "include_adult": "false"}
    if year:
        params["primary_release_year"] = year
    results = tmdb_get("/search/movie", params).get("results") or []
    if not results and year:  # retry without the year constraint
        results = tmdb_get("/search/movie", {"query": name, "include_adult": "false"}).get("results") or []
    stripped = _cjk_space_stripped(name)
    if not results and stripped:
        results = tmdb_get("/search/movie", {"query": stripped, "include_adult": "false"}).get("results") or []
    return results


def _search_movie(name: str, year: str | None) -> tuple[dict | None, bool]:
    """Returns (result, is_tv). TV Time sometimes logs an item as a movie
    whose TMDB entry is actually a TV show (observed with short-form/
    streaming-original series, e.g. "Die Hart 2: Die Harter") — a plain
    movie search finds nothing for those, so once the movie-side retries are
    exhausted we also try `_search_tv`, which already tries harder
    (year-splitting, CJK-space retry) than duplicating that logic here.
    """
    try:
        results = _movie_search_results(name, year)
    except Exception:
        _log.warning("TMDB movie search failed for %r", name, exc_info=True)
        return None, False
    if results:
        return results[0], False
    tv_found = _search_tv(name)  # already tries its own fuzzy fallback internally
    if tv_found:
        return tv_found, True
    return _fuzzy_search(name, "movie"), False


# TV Time has no season/episode concept for one-off specials and OVAs, so it
# logs them as a standalone item instead of folding them into the parent
# show's episode history — title search then fails outright, since neither a
# show nor a movie by that exact name exists on TMDB; it only exists as one
# specific episode of a show. TV Time uses more than one naming convention
# for this, so several splits are tried, broadest/most reliable first:
#   "進撃の巨人 - Wall Sina, Goodbye 前編"        (Attack on Titan S0E17)
#   "Thus Spoke Kishibe Rohan 2: Mutsu-kabe Hill" (a franchise-entry ordinal
#                                                   on the show side, S1E2)
# A wrong split just fails to resolve a show, or resolves one whose episode
# list doesn't contain the episode part, and falls through safely either way
# — see _match_episode_in_pool's containment check and similarity floor.
def _show_episode_splits(name: str) -> list[tuple[str, str]]:
    candidates: list[tuple[str, str]] = []
    if " - " in name:
        show_part, _, episode_part = name.partition(" - ")
        candidates.append((show_part.strip(), episode_part.strip()))
    if ": " in name:
        show_part, _, episode_part = name.rpartition(": ")
        show_part, episode_part = show_part.strip(), episode_part.strip()
        if show_part and episode_part:
            candidates.append((show_part, episode_part))
            trimmed = re.sub(r"\s+\d{1,2}$", "", show_part)
            if trimmed != show_part:
                candidates.append((trimmed, episode_part))
    return [(s, e) for s, e in candidates if s and e]


def _show_episode_pool(tmdb_id: int) -> list[dict]:
    """Every episode of a show, season 0 (specials) included, as {season,
    episode, name} — the only way to check whether a name is one specific
    episode, since TMDB has no "search episodes by name" endpoint.
    """
    episodes: list[dict] = []
    try:
        show = tmdb_get(f"/tv/{tmdb_id}")
    except Exception:
        _log.warning("TMDB show fetch failed for tmdb_id=%s", tmdb_id, exc_info=True)
        return episodes
    for s in show.get("seasons") or []:
        season_number = s.get("season_number")
        if season_number is None:
            continue
        try:
            season = tmdb_get(f"/tv/{tmdb_id}/season/{season_number}")
        except Exception:
            _log.warning("TMDB season fetch failed for tmdb_id=%s season=%s", tmdb_id, season_number, exc_info=True)
            continue
        for ep in season.get("episodes") or []:
            episodes.append({
                "season": season_number,
                "episode": ep.get("episode_number"),
                "name": ep.get("name") or "",
            })
    return episodes


_EPISODE_DECORATION_RE = re.compile(r"[(（][^)）]*[)）]|[前後]編\s*$")
_EPISODE_THRESHOLD = 0.75


def _episode_core(name: str) -> str:
    """Strip parenthetical part-numbers ("(1)") and the Japanese part-marker
    suffixes ("前編"/"後編", "part 1"/"part 2") that differ between how TV
    Time names a special and how TMDB's episode list does — leaving just the
    part likely to appear, verbatim, inside the other string.
    """
    return _EPISODE_DECORATION_RE.sub("", name).strip().casefold()


def _episode_similarity(episode_part: str, candidate_name: str) -> float:
    """A resolved show's own episode named "Lost Girls: Wall Sina, Goodbye
    (1)" is a superset of the export's plainer "Wall Sina, Goodbye 前編", not
    a near-identical string — so containment of one's decoration-stripped
    core in the other is a stronger, and here safer, signal than raw
    character-sequence similarity: a wrong pick only misfiles one episode of
    a show already anchored by an earlier exact match, not a whole extra
    title.
    """
    a, b = episode_part.strip().casefold(), candidate_name.strip().casefold()
    if not a or not b:
        return 0.0
    core_a, core_b = _episode_core(a), _episode_core(b)
    if (core_a and core_a in b) or (core_b and core_b in a):
        return 0.9
    return difflib.SequenceMatcher(None, a, b).ratio()


def _match_episode_in_pool(episode_part: str, pool: list[dict]) -> dict | None:
    best, best_score = None, 0.0
    for ep in pool:
        score = _episode_similarity(episode_part, ep["name"])
        if score > best_score:
            best, best_score = ep, score
    return best if best is not None and best_score >= _EPISODE_THRESHOLD and best["episode"] is not None else None


def _reconcile_show_entry(entry: LibraryEntry, incoming: dict) -> bool:
    """Merge import data into a show the user already tracks. Returns whether
    anything actually changed.

    Status is intentionally left untouched here: TV Time's followed/archived
    flags are a weak guess next to whatever the user already set, and could
    wrongly downgrade e.g. a manually-set "watching" to "want_to_watch". The
    one legitimate status upgrade — all episodes now watched -> completed —
    is derived from actual episode counts after history is merged, below.
    """
    changed = False
    if incoming.get("is_favorite") and not entry.is_favorite:
        entry.is_favorite = True
        changed = True
    if entry.rating is None and incoming.get("rating") is not None:
        entry.rating = incoming["rating"]
        changed = True
    return changed


def _reconcile_movie_entry(entry: LibraryEntry, incoming: dict) -> bool:
    """Merge import data into a movie the user already tracks. Returns
    whether anything actually changed.

    "watched" from TV Time is a fact, not a guess, so it's allowed to
    upgrade status forward — but never downgrade an already-completed entry.
    """
    if incoming.get("status") == WatchStatus.completed and entry.status != WatchStatus.completed:
        entry.status = WatchStatus.completed
        return True
    return False


@dataclass(frozen=True)
class _EntryRequest:
    """One import row's identity and data, as _upsert_library_entry takes it."""

    user_id: int
    media_type: MediaType
    tmdb_id: int | None
    title: str
    title_meta: dict
    entry_fields: dict
    title_key: tuple
    tmdb_key: tuple | None
    existing_map: dict
    reconcile: Callable[[LibraryEntry, dict], bool]
    tvdb_id: int | None = None
    tvdb_key: tuple | None = None
    tvdb_episodes: list[dict] | None = None


_NOTHING = (None, False, False, False, False)


def _upsert_library_entry(req: _EntryRequest) -> tuple[int | None, bool, bool, bool, bool]:
    """Insert or reconcile one LibraryEntry, on its own session.

    `req.existing_map` holds the identities the user already tracked *before*
    this import started, mapped to their entry id — those get merged via
    `reconcile` instead of skipped, so e.g. a newly-watched season on a show
    already in the library still gets its episode history imported. It's
    read-only after being built, so no locking is needed to consult it.

    Two rows *within this run* can still resolve to the same brand-new
    title; rather than reserve identities up front (and drop the loser),
    both are allowed to race the insert and the DB's unique constraint
    (uq_user_title) picks the winner — the loser catches the IntegrityError,
    looks up what the winner just created, and reconciles into that instead
    of losing its data.

    `tvdb_id`/`tvdb_key`/`tvdb_episodes` are TheTVDB v4 fallback identity for
    a show TMDB hasn't matched (see _match_show) — checked as a second
    existing_map key (after tmdb_key, before title_key) and, for a title that
    still has no tmdb_id, backfilled/synced the same way tmdb_id is.

    Returns (item_id, is_new, changed, error, duplicate_in_run). `error` is
    only True when the row failed for an infra reason (DB hiccup, unexpected
    exception). `duplicate_in_run` is True only for the race loser above: the
    identity wasn't in `existing_map`, it just lost a same-run race to a
    sibling row for the same title — the caller must not count that as
    "already in your library", since on a brand-new account nothing could be.
    """
    item_id = _existing_item_id(req)
    is_new = item_id is None
    db = SessionLocal()
    try:
        if is_new:
            return _insert_entry(db, req)
        entry = db.get(LibraryEntry, item_id, with_for_update=True)
        if entry is None:
            return _NOTHING
        _backfill(db, req, entry.title_ref)  # title_id is a NOT NULL foreign key
        changed = req.reconcile(entry, req.entry_fields)
        if changed:
            date_latest_status(db, item_id, None)  # an import's status change has no known moment
        db.commit()
        return item_id, False, changed, False, False
    except Exception:
        db.rollback()
        _log.warning("Upsert failed for %r (user_id=%s)", req.title, req.user_id, exc_info=True)
        return None, is_new, False, True, False
    finally:
        db.close()


def _existing_item_id(req: _EntryRequest) -> int | None:
    item_id = req.existing_map.get(req.tmdb_key) if req.tmdb_key else None
    if item_id is None and req.tvdb_key:
        item_id = req.existing_map.get(req.tvdb_key)
    if item_id is None:
        item_id = req.existing_map.get(req.title_key)
    return item_id


def _insert_entry(db: Session, req: _EntryRequest) -> tuple[int | None, bool, bool, bool, bool]:
    db_title = find_or_create_title(
        db,
        TitleSpec(req.media_type, tmdb_id=req.tmdb_id, title=req.title, tvdb_id=req.tvdb_id, **req.title_meta),
    )
    entry = LibraryEntry(user_id=req.user_id, title_id=db_title.id, **req.entry_fields)
    db.add(entry)
    try:
        db.flush()
        date_latest_status(db, entry.id, None)  # the status it starts with has no known moment
        db.commit()
    except IntegrityError:
        return _recover_from_race(db, req)
    db.refresh(entry)
    if req.tvdb_episodes and db_title.tmdb_id is None:
        sync_tvdb_episodes(db, db_title, req.tvdb_episodes)
        db.commit()
    return entry.id, True, False, False, False


def _recover_from_race(db: Session, req: _EntryRequest) -> tuple[int | None, bool, bool, bool, bool]:
    """A sibling row inserted the same title first: reconcile into that entry."""
    db.rollback()
    winner_title = find_title(db, TitleSpec(req.media_type, tmdb_id=req.tmdb_id, title=req.title, tvdb_id=req.tvdb_id))
    winner = (
        db.query(LibraryEntry).filter_by(user_id=req.user_id, title_id=winner_title.id).with_for_update().first()
        if winner_title
        else None
    )
    if winner is None:
        return _NOTHING
    _backfill(db, req, winner_title)  # winner was found through winner_title
    changed = req.reconcile(winner, req.entry_fields)
    if changed:
        date_latest_status(db, winner.id, None)
    db.commit()
    return winner.id, False, changed, False, True


def _backfill(db: Session, req: _EntryRequest, title_row: Title) -> None:
    fill = TitleFill(
        title=req.title,
        poster_url=req.title_meta.get("poster_url"),
        runtime_minutes=req.title_meta.get("runtime_minutes"),
        total_episodes=req.title_meta.get("total_episodes"),
    )
    if req.tmdb_id is not None:
        backfill_title_tmdb_id(db, title_row, req.tmdb_id, fill=fill)
    elif req.tvdb_id is not None:
        backfill_title_tvdb_id(db, title_row, req.tvdb_id, fill=fill)
    if inspect(title_row).deleted:
        # tmdb_id/tvdb_id was already claimed by another Title: merged
        # into it and this row no longer exists — nothing left to sync.
        return
    if req.tvdb_episodes and title_row.tmdb_id is None:
        sync_tvdb_episodes(db, title_row, req.tvdb_episodes)


def _show_rating(row: dict | None) -> int | None:
    """TV Time's 1-5 stars or 1-10 grade on our 1-100 scale. "0" is its way
    of writing "not rated"."""
    raw = number_cell((row or {}).get("rating")) or 0
    if raw <= 0:
        return None
    return min(100, raw * 20 if raw <= 5 else raw * 10)


def _sync_progress(item: LibraryEntry, watches: list[EpisodeWatch]) -> None:
    """Counters and auto-status of a show from its (non-empty) watches."""
    item.episodes_watched = len(watches)
    last = max(watches, key=lambda w: (w.season, w.episode))
    item.current_season, item.current_episode = last.season, last.episode
    # "dropped"/"paused" are deliberate calls the user made; reaching
    # 100% watched shouldn't silently override them.
    if (
        item.total_episodes
        and regular_episode_count(watches) >= item.total_episodes
        and item.status not in (WatchStatus.dropped, WatchStatus.paused)
    ):
        item.status = caught_up_status(item)
        date_latest_status(object_session(item), item.id, None)


@dataclass(frozen=True)
class _ShowLookups:
    """The per-run TV Time data a show row is looked up in."""

    followed: dict
    for_later: set
    rates: dict


def _show_watch_status(tvdb_id: str, f: dict, for_later: set) -> WatchStatus:
    if tvdb_id in for_later:
        return WatchStatus.want_to_watch
    if f.get("archived") == "1":
        return WatchStatus.dropped
    return WatchStatus.watching


def _show_final_title(found: dict | None, tvdb_fallback: dict | None, name: str) -> str:
    if found:
        return found["name"].strip()
    if tvdb_fallback:
        return (tvdb_fallback.get("name") or name).strip()
    return name


def _show_title_meta(details: dict, tvdb_fallback: dict | None) -> dict:
    fallback = tvdb_fallback or {}
    return {
        "poster_url": details.get("poster_url") or fallback.get("poster_url"),
        "runtime_minutes": details.get("runtime_minutes") or fallback.get("runtime_minutes"),
        "total_episodes": details.get("total_episodes") or fallback.get("total_episodes"),
        "genres": details.get("genres"),
        "year": fallback.get("year"),
    }


class _ShowKeys(NamedTuple):
    tvdb_id: int | None
    title_key: tuple
    tmdb_key: tuple | None
    tvdb_key: tuple | None


def _show_keys(tvdb_id: str, name: str, tmdb_id: int | None) -> _ShowKeys:
    """The TVDB id and the title, TMDB and TVDB keys identifying one show row.

    TV Time's own tv_show_id *is* a TheTVDB series id — a stable identity
    regardless of whether TVDB's extended-record fetch succeeded this run.
    The title key uses the raw TV Time name, not the resolved title: an entry
    created by an earlier unmatched import used title_key from `name`, and a
    later run that now resolves TMDB's (translated) title must still find it.
    """
    resolved_tvdb_id = int(tvdb_id) if tvdb_id.isdecimal() else None
    title_key = ("tv_show", normalize_title_key(name))
    tmdb_key = ("tv_show", tmdb_id) if tmdb_id else None
    tvdb_key = ("tv_show_tvdb", resolved_tvdb_id) if resolved_tvdb_id else None
    return _ShowKeys(resolved_tvdb_id, title_key, tmdb_key, tvdb_key)


def _process_show(
    user_id: int,
    row: dict,
    lookups: _ShowLookups,
    *,
    existing_map: dict,
) -> tuple[str, int | None, str | None, bool, bool, bool, bool] | None:
    """Match one show row against TMDB and insert it. Runs in a worker thread."""
    tvdb_id = row.get("tv_show_id") or ""
    name = (row.get("tv_show_name") or "").strip()
    if not name:
        return None

    found, details, tvdb_fallback = _match_show(tvdb_id, name)
    tmdb_id = found["id"] if found else None
    # TV Time's own tv_show_id *is* a TheTVDB series id — a stable identity
    # regardless of whether TVDB's extended-record fetch succeeded this run.
    keys = _show_keys(tvdb_id, name, tmdb_id)
    request = _EntryRequest(
        user_id=user_id,
        media_type=MediaType.tv_show,
        tmdb_id=tmdb_id,
        title=_show_final_title(found, tvdb_fallback, name),
        title_meta=_show_title_meta(details, tvdb_fallback),
        entry_fields={
            "status": _show_watch_status(tvdb_id, lookups.followed.get(tvdb_id, {}), lookups.for_later),
            "is_favorite": row.get("is_favorited") == "1",
            "rating": _show_rating(lookups.rates.get(tvdb_id)),
        },
        title_key=keys.title_key,
        tmdb_key=keys.tmdb_key,
        existing_map=existing_map,
        reconcile=_reconcile_show_entry,
        tvdb_id=keys.tvdb_id,
        tvdb_key=keys.tvdb_key,
        tvdb_episodes=tvdb_fallback.get("episodes") if tvdb_fallback else None,
    )
    item_id, *outcome = _upsert_library_entry(request)
    # unmatched (both TMDB and TVDB came up empty) feeds the comment/rewatch
    # skip-lists and the OVA-episode-split fallback. A TVDB fallback still gets
    # a real LibraryEntry, so it's not "unmatched" even though tmdb_id is None.
    return tvdb_id, item_id, (name if not found and not tvdb_fallback else None), *outcome


def _movie_title_meta(found: dict | None, release: str, m: dict) -> dict:
    year = int(release[:4]) if release[:4].isdecimal() else (int(m["year"]) if m["year"] else None)
    return {
        "year": year,
        "runtime_minutes": m["runtime"],
        "poster_url": f"{POSTER_BASE}{found['poster_path']}" if found and found.get("poster_path") else None,
    }


def _release_of(found: dict | None, media_type: MediaType) -> str:
    """The TMDB release (film) or first-air (show) date of a match, or ""."""
    field = "first_air_date" if media_type == MediaType.tv_show else "release_date"
    return (found or {}).get(field) or ""


def _movie_final_title(found: dict | None, name: str, media_type: MediaType) -> str:
    # A TV fallback match uses "name" instead of the movie "title" field.
    field = "name" if media_type == MediaType.tv_show else "title"
    return ((found or {}).get(field) or name).strip()


def _process_movie(
    user_id: int,
    name: str,
    m: dict,
    *,
    existing_map: dict,
) -> tuple[int | None, str | None, bool, bool, bool, bool]:
    """Match one movie against TMDB and insert it. Runs in a worker thread."""
    found, is_tv = _search_movie(name, m["year"])
    tmdb_id = found["id"] if found else None
    # A TV fallback match is recorded as a tv_show entry so its library card,
    # poster and genres come from the right TMDB endpoint, not a movie one.
    media_type = MediaType.tv_show if is_tv else MediaType.film
    unmatched = name if not found else None
    # keyed on the raw name, not the resolved title — see _process_show for why.
    request = _EntryRequest(
        user_id=user_id,
        media_type=media_type,
        tmdb_id=tmdb_id,
        title=_movie_final_title(found, name, media_type),
        title_meta=_movie_title_meta(found, _release_of(found, media_type), m),
        entry_fields={"status": WatchStatus.completed if m["watched"] else WatchStatus.want_to_watch},
        title_key=(media_type.value, normalize_title_key(name)),
        tmdb_key=(media_type.value, tmdb_id) if tmdb_id else None,
        existing_map=existing_map,
        reconcile=_reconcile_movie_entry,
    )
    item_id, *outcome = _upsert_library_entry(request)
    if item_id is not None and m["watched"]:
        _stamp_film_watch(item_id, *_dated(m["watched_at"]))
    return item_id, unmatched, *outcome


# -------- list-object parsing and title resolution --------

# Every map[...] block in the objects column of lists-prod-lists.csv.
# Values inside a map never contain spaces, brackets, or colons (confirmed on
# a real GDPR export) — safe to split on whitespace then on the first colon.
_MAP_BLOCK_RE = re.compile(r"map\[([^\]]*)\]")


def _parse_list_objects(raw: str) -> list[dict]:
    """Parse the Go fmt.Sprintf('%v', ...) objects column from lists-prod-lists.csv.

    Format: [map[key:value key:value ...] map[...] ...]
    Confirmed keys: created_at (unix epoch float), type (movie|series), uuid,
    id (series only — TheTVDB series id, same numbering space as tv_show_id).
    Order within the array is insertion order (created_at ascending in the
    observed sample) and is used directly for ListItem.position.
    """
    raw = raw.strip()
    if not raw:
        return []
    if not raw.startswith("[") or not raw.endswith("]"):
        return []
    result = []
    for m in _MAP_BLOCK_RE.finditer(raw):
        inner = m.group(1).strip()
        if not inner:
            continue
        obj: dict = {}
        for token in inner.split():
            key, sep, val = token.partition(":")
            if sep:
                obj[key] = val
        if obj:
            result.append(obj)
    return result


def _resolve_list_series(tvdb_id: str, db) -> int | None:
    """Resolve a TVDB series id to a Title.id, creating the Title if needed.

    Called only for shows that appear in a custom list but were never
    tracked/followed in this import's show pass (so not yet in items_by_tvdb).
    Does NOT create a LibraryEntry — being in a list is not the same as
    tracking. Returns None when neither TMDB nor TVDB has any data for this id.
    """
    tmdb_found = _find_tv_by_tvdb(tvdb_id)
    if tmdb_found:
        tmdb_id = tmdb_found["id"]
        name = (tmdb_found.get("name") or "").strip() or f"Show {tvdb_id}"
        title_row = find_or_create_title(db, TitleSpec(MediaType.tv_show, tmdb_id=tmdb_id, title=name))
        return title_row.id
    extended = fetch_series_extended(tvdb_id)
    if extended:
        smry = series_summary(tvdb_id, extended)
        fallback_name = (smry.get("name") or "").strip()
        if fallback_name:
            resolved_tvdb_id = int(tvdb_id) if tvdb_id.isdecimal() else None
            title_row = find_or_create_title(
                db, TitleSpec(MediaType.tv_show, title=fallback_name, tvdb_id=resolved_tvdb_id)
            )
            return title_row.id
    return None


def _resolve_list_movie(name: str, year: str | None, db) -> int | None:
    """Resolve a movie name/year to a Title.id, creating the Title if needed.

    Called only for movies that appear in a list but weren't processed in the
    movie pass. Does NOT create a LibraryEntry. Returns None only when name is
    blank (can't create a nameless title — the caller already checked the uuid
    against movie_events before calling this, so blank name should be rare).
    """
    if not name:
        return None
    found, is_tv = _search_movie(name, year)
    if found:
        tmdb_id = found["id"]
        final_name = (found.get("title" if not is_tv else "name") or name).strip()
        media_type = MediaType.tv_show if is_tv else MediaType.film
    else:
        tmdb_id = None
        final_name = name
        media_type = MediaType.film
    title_row = find_or_create_title(db, TitleSpec(media_type, tmdb_id=tmdb_id, title=final_name))
    return title_row.id


def _rewatch_count(value: str | None) -> int:
    """How often TV Time says an episode was rewatched, 0 when it doesn't say."""
    try:
        count = int(value or 0)
    except ValueError:
        return 0
    return min(max(count, 0), MAX_EPISODE_REWATCHES)


class _RewatchImport:
    """Tops each episode's WatchEvent rows up to the export's count. Keeps
    what it added itself: the session doesn't autoflush, and two rows can
    name one episode (two TV Time shows resolved to the same title)."""

    def __init__(self, db: Session, summary: dict):
        self._db = db
        self._summary = summary
        self._events: dict[tuple[int, int, int], int] = {}
        self._added = 0

    def add(self, item_id: int | None, row: dict) -> None:
        season, episode = episode_cell(row.get("episode_season_number")), episode_cell(row.get("episode_number"))
        count = _rewatch_count(row.get("cpt"))
        tracked = item_id is not None and self._db.get(LibraryEntry, item_id) is not None
        if not tracked or season is None or episode is None or not count:
            self._summary["rewatches_skipped"] += 1
            return
        self._top_up((item_id, season, episode), count, row)

    def _top_up(self, key: tuple[int, int, int], count: int, row: dict) -> None:
        item_id, season, episode = key
        where = {"media_item_id": item_id, "season": season, "episode": episode}
        watched_at, origin = _dated(_parse_dt(row.get("updated_at")) or _parse_dt(row.get("created_at")))
        if key not in self._events:
            self._events[key] = self._db.query(WatchEvent).filter_by(**where).count()
            if self._db.query(EpisodeWatch).filter_by(**where).first() is None:
                self._db.add(EpisodeWatch(**where, watched_at=watched_at, date_origin=origin))
        missing = min(count - self._events[key], MAX_IMPORT_REWATCHES - self._added)
        if missing <= 0:
            return
        self._db.add_all(WatchEvent(**where, watched_at=watched_at, date_origin=origin) for _ in range(missing))
        self._events[key] += missing
        self._added += missing
        self._summary["rewatches"] += missing


def _finish_failed(user_id: int, error: str, summary: dict) -> None:
    _set(user_id, stage="Failed", finished=True, error=error, summary=summary)
    _mark_job_finished(user_id, error, summary)


def abandon_job(user_id: int, error: str) -> None:
    """Record a claimed job whose worker never ran as failed: no longer reported
    as running, and not left unfinished in the database."""
    _finish_failed(user_id, error, _empty_summary())


def _empty_summary() -> dict:
    return {
        "shows": 0,
        "updated": 0,
        "episodes": 0,
        "movies": 0,
        "lists": 0,
        "lists_updated": 0,
        "list_items": 0,
        "list_items_skipped": 0,
        "comments": 0,
        "comments_skipped": 0,
        "rewatches": 0,
        "rewatches_skipped": 0,
        "skipped": 0,
        "errors": 0,
        "unmatched": [],
    }


def _movies_from_events(movie_events: list[dict]) -> dict[str, dict]:
    """Per movie name: whether it was watched, its runtime, year and first watch time."""
    movies: dict[str, dict] = {}
    for ev in movie_events:
        name = (ev.get("movie_name") or "").strip()
        if name:
            fresh = {"watched": False, "runtime": None, "year": None, "watched_at": None}
            _fold_movie_event(movies.setdefault(name, fresh), ev)
    return movies


def _dated(parsed: datetime | None) -> tuple[datetime, DateOrigin]:
    """A watch's date from the file with its origin (imported), or the import's
    time with origin assumed when the file has none (item 61)."""
    if parsed is not None:
        return parsed, DateOrigin.imported
    return datetime.now(UTC), DateOrigin.assumed


def _stamp_film_watch(item_id: int, watched_at: datetime, origin: DateOrigin) -> None:
    """A film TV Time reports as watched gets its first watch with that date
    and its Home stamp. A film that already has a whole-item watch keeps its own."""
    db = SessionLocal()
    try:
        entry = db.get(LibraryEntry, item_id, with_for_update=True)
        if entry is None:
            return
        has_first = (
            db.query(WatchEvent)
            .filter(WatchEvent.media_item_id == item_id, WatchEvent.season.is_(None), WatchEvent.episode.is_(None))
            .first()
        )
        if has_first is None:
            db.add(
                WatchEvent(
                    media_item_id=item_id,
                    season=None,
                    episode=None,
                    is_initial=True,
                    watched_at=watched_at,
                    date_origin=origin,
                )
            )
            refresh_last_watched(db, entry)
        db.commit()
    except Exception:
        db.rollback()
        _log.warning("Could not date the watch of film %s", item_id, exc_info=True)
        raise
    finally:
        db.close()


def _fold_movie_event(m: dict, ev: dict) -> None:
    if ev.get("type") in ("watch", "rewatch"):
        m["watched"] = True
        m["watched_at"] = m["watched_at"] or _parse_dt(ev.get("created_at"))
    runtime = number_cell(ev.get("runtime"))
    if runtime and runtime > 0:
        m["runtime"] = round(runtime / 60)  # seconds -> minutes
    release = ev.get("release_date") or ""
    if len(release) >= 4 and release[:4].isdecimal():
        m["year"] = release[:4]


def _movie_uuids(movie_events: list[dict]) -> dict[str, tuple[str, str | None]]:
    """uuid -> (movie name, year) from the movie tracking rows. The join works
    because tracking-prod-records.csv carries a uuid column on every row, and
    list movie objects reference items by that uuid."""
    uuid_to_movie: dict[str, tuple[str, str | None]] = {}
    for ev in movie_events:
        ev_uuid = (ev.get("uuid") or "").strip()
        ev_name = (ev.get("movie_name") or "").strip()
        if ev_uuid and ev_name:
            release = ev.get("release_date") or ""
            ev_year = release[:4] if len(release) >= 4 and release[:4].isdecimal() else None
            uuid_to_movie.setdefault(ev_uuid, (ev_name, ev_year))
    return uuid_to_movie


def _list_name(row: dict) -> str:
    """The list's name: its own name, the label of a built-in favourites list,
    or a date-stamped fallback the user can rename after import."""
    raw_name = (row.get("name") or "").strip()
    s_key = (row.get("s_key") or "").strip()
    if raw_name:
        return raw_name
    if s_key == "favorite-movies":
        return "Favorite Movies"
    if s_key == "favorite-series":
        return "Favorite Shows"
    created_at_str = (row.get("created_at") or "").strip()
    created_at_dt = _parse_dt(created_at_str)
    if created_at_dt:
        date_str = created_at_dt.strftime("%Y-%m-%d")
    else:
        date_str = created_at_str[:10] if len(created_at_str) >= 10 else "unknown"
    return f"Imported list ({date_str})"


def _find_special_episode(name: str, season_cache: dict[int, list[dict]]) -> tuple[dict, dict, str] | None:
    """(show, episode, show part) for a name that splits into a show and an
    episode the show has, or None. Several splits are tried per name."""
    for candidate_show, candidate_episode in _show_episode_splits(name):
        found = _search_tv(candidate_show)
        if not found:
            continue
        tmdb_id = found["id"]
        pool = season_cache.get(tmdb_id)
        if pool is None:
            pool = _show_episode_pool(tmdb_id)
            season_cache[tmdb_id] = pool
        matched = _match_episode_in_pool(candidate_episode, pool)
        if matched is not None:
            return found, matched, candidate_show
    return None


@dataclass(frozen=True)
class _CommentTarget:
    """Where a root comment goes: the entry it hangs off (None when unmatched),
    its season and episode (None for a show- or movie-level comment), and its text."""

    item_id: int | None
    season: int | None
    episode: int | None
    text: str


@dataclass(frozen=True)
class _ListCaches:
    """Lookups a lists pass shares: movie uuid -> name, and the title ids
    already resolved for TVDB shows and movie names."""

    uuid_to_movie: dict[str, tuple[str, str | None]]
    tvdb_titles: dict[str, int | None]
    movie_titles: dict[str, int | None]


class _Import:
    """The state one TV Time import run shares between its phases. Each phase
    is a method, run in the order the export depends on."""

    def __init__(self, db: Session, user_id: int, summary: dict) -> None:
        self.db = db
        self.user_id = user_id
        self.summary = summary
        self.zf = None
        self.show_rows: list[dict] = []
        self.followed: dict = {}
        self.for_later: set = set()
        self.rates: dict = {}
        self.episode_events: list[dict] = []
        self.movie_events: list[dict] = []
        self.existing_map: dict = {}
        self.items_by_tvdb: dict[str, int] = {}
        self.items_by_movie: dict[str, int] = {}
        self.show_results: list[tuple[str, int, bool, bool, bool]] = []
        self.name_to_tvdb: dict[str, str] = {}
        self.seen: set[tuple] = set()
        self.touched_items: set[int] = set()
        self._title_comment_cache: dict[int, dict[tuple, int]] = {}
        self._reply_comment_cache: dict[int, dict[str, int]] = {}

    def execute(self, zip_bytes: bytes) -> None:
        self.zf = open_export(zip_bytes)
        self._read_show_files()
        self._load_existing_titles()
        self._match_shows()
        self._import_episode_history()
        self._count_show_outcomes()
        self._sync_progress_for(self.items_by_tvdb.values())
        self._import_movies()
        self._import_special_episodes()
        self._import_lists()
        self._import_comments()
        self._import_rewatches()
        self.summary["unmatched"] = self.summary["unmatched"][:20]

    def _read_show_files(self) -> None:
        zf = self.zf
        self.show_rows = read_csv(zf, "user_tv_show_data.csv")
        self.followed = {r["tv_show_id"]: r for r in read_csv(zf, "followed_tv_show.csv")}
        self.for_later = {
            r["tv_show_id"] for r in read_csv(zf, "user_show_special_status.csv") if r.get("status") == "for_later"
        }
        self.rates = {r["tv_show_id"]: r for r in read_csv(zf, "tv_show_rate.csv")}
        self.episode_events = read_csv(zf, "tracking-prod-records-v2.csv")
        self.movie_events = read_csv(zf, "tracking-prod-records.csv")

    def _load_existing_titles(self) -> None:
        user_rows = (
            self.db.query(LibraryEntry.id, Title)
            .join(Title, LibraryEntry.title_id == Title.id)
            .filter(LibraryEntry.user_id == self.user_id)
            .all()
        )
        # Identity (media_type, tmdb_id-or-title_key) -> the user's existing
        # entry id, for titles already tracked before this import started.
        # _upsert_library_entry merges into these instead of skipping them,
        # so e.g. a new season on an already-tracked show still gets imported.
        for entry_id, t in user_rows:
            if t.tmdb_id:
                self.existing_map[(t.media_type.value, t.tmdb_id)] = entry_id
            if t.tvdb_id:
                self.existing_map[("tv_show_tvdb", t.tvdb_id)] = entry_id
            self.existing_map[(t.media_type.value, t.title_key or normalize_title_key(t.title))] = entry_id

    def _match_shows(self) -> None:
        # Each row is matched against TMDB and inserted/reconciled (own session)
        # inside one worker call, so both the network round trip and the write
        # happen in parallel. Bucketing into shows/updated/skipped is deferred
        # until after episode history is merged below, since a show reconciled
        # here with no favorite/rating change can still gain a new season's
        # worth of episodes in the next step.
        user_id = self.user_id
        _set(user_id, stage="Matching shows", done=0, total=len(self.show_rows))
        done = 0
        lookups = _ShowLookups(self.followed, self.for_later, self.rates)
        with ThreadPoolExecutor(max_workers=MATCH_WORKERS) as pool:
            futures = [
                pool.submit(_process_show, user_id, row, lookups, existing_map=self.existing_map)
                for row in self.show_rows
            ]
            for fut in as_completed(futures):
                done += 1
                _set(user_id, done=done)
                result = fut.result()
                if result is not None:
                    self._record_show_result(result)

    def _record_show_result(self, result: tuple) -> None:
        tvdb_id, item_id, unmatched, is_new, changed, error, duplicate_in_run = result
        if item_id is not None:
            self.items_by_tvdb[tvdb_id] = item_id
            self.show_results.append((tvdb_id, item_id, is_new, changed, duplicate_in_run))
        elif error:
            self.summary["errors"] += 1
        else:
            self.summary["skipped"] += 1
        if unmatched:
            self.summary["unmatched"].append(unmatched)

    def _import_episode_history(self) -> None:
        # Seed with episodes already on record (whether from a manual mark or
        # a prior import) so merging into an existing show's history doesn't
        # try to re-insert them and trip the uq_item_episode constraint.
        db, user_id, summary = self.db, self.user_id, self.summary
        _set(user_id, stage="Importing episode history", done=0, total=len(self.episode_events))
        self.seen = set(
            db.query(EpisodeWatch.media_item_id, EpisodeWatch.season, EpisodeWatch.episode)
            .filter(EpisodeWatch.media_item_id.in_(self.items_by_tvdb.values()))
            .all()
        )
        dropped: Counter[str] = Counter()
        for n, ev in enumerate(self.episode_events, 1):
            if n % 500 == 0:
                _set(user_id, done=n)
                db.commit()
            item_id = self.items_by_tvdb.get(ev.get("s_id") or "")
            season, episode = episode_cell(ev.get("s_no")), episode_cell(ev.get("ep_no"))
            if not item_id or season is None or episode is None:
                dropped["episode watches of no known show or number"] += 1
                continue
            key = (item_id, season, episode)
            if key in self.seen:
                continue
            self.seen.add(key)
            watched_at, origin = _dated(_parse_dt(ev.get("created_at")))
            db.add(
                EpisodeWatch(
                    media_item_id=item_id,
                    season=season,
                    episode=episode,
                    watched_at=watched_at,
                    date_origin=origin,
                )
            )
            self.touched_items.add(item_id)
            summary["episodes"] += 1
        log_dropped(user_id, "watch history", dropped)
        db.commit()

    def _count_show_outcomes(self) -> None:
        # A row that lost a same-run race to a sibling resolving to the same
        # identity is left uncounted: that sibling already put this item_id in
        # exactly one bucket. Counting it again would double-count one title.
        for _tvdb_id, item_id, is_new, changed, duplicate_in_run in self.show_results:
            if is_new:
                self.summary["shows"] += 1
            elif not duplicate_in_run:
                touched = item_id in self.touched_items
                self.summary["updated" if changed or touched else "skipped"] += 1

    def _sync_progress_for(self, item_ids) -> None:
        """Recompute the counters and auto-status of each entry that has watches."""
        for item_id in item_ids:
            watches = self.db.query(EpisodeWatch).filter(EpisodeWatch.media_item_id == item_id).all()
            if not watches:
                continue
            item = self.db.get(LibraryEntry, item_id)
            _sync_progress(item, watches)
        self.db.commit()

    def _import_movies(self) -> None:
        movies = _movies_from_events(self.movie_events)
        _set(self.user_id, stage="Matching movies", done=0, total=len(movies))
        done = 0
        with ThreadPoolExecutor(max_workers=MATCH_WORKERS) as pool:
            fut_to_name: dict = {}
            for name, m in movies.items():
                # A movie already tracked under this exact name that TV Time
                # doesn't report as watched has nothing to reconcile (only
                # "watched" ever changes an existing entry) — skip the TMDB
                # search entirely rather than re-matching every re-run.
                existing_id = self.existing_map.get(("film", normalize_title_key(name)))
                if not m["watched"] and existing_id is not None:
                    self.items_by_movie[normalize_title_key(name)] = existing_id
                    done += 1
                    self.summary["skipped"] += 1
                    _set(self.user_id, done=done)
                    continue
                fut_to_name[pool.submit(_process_movie, self.user_id, name, m, existing_map=self.existing_map)] = name
            for fut in as_completed(fut_to_name):
                done += 1
                _set(self.user_id, done=done)
                self._record_movie_result(fut_to_name[fut], fut.result())

    def _record_movie_result(self, name: str, result: tuple) -> None:
        item_id, unmatched, is_new, changed, error, duplicate_in_run = result
        summary = self.summary
        if item_id is not None:
            self.items_by_movie[normalize_title_key(name)] = item_id
            if is_new:
                summary["movies"] += 1
            elif not duplicate_in_run:  # a duplicate was already counted by the sibling that won the insert race
                summary["updated" if changed else "skipped"] += 1
        elif error:
            summary["errors"] += 1
        else:
            summary["skipped"] += 1
        if unmatched:
            summary["unmatched"].append(unmatched)

    def _import_special_episodes(self) -> None:
        # Anything still unmatched gets one more look: if it splits into a
        # show name and an episode name (see _show_episode_splits), the show
        # resolves, and that show actually has an episode with that name
        # (specials included), it's really a watch on that show, not a
        # missing title.
        still_unmatched: list[str] = []
        season_cache: dict[int, list[dict]] = {}
        touched_by_fallback: set[int] = set()
        movies = _movies_from_events(self.movie_events)
        for name in self.summary["unmatched"]:
            match = _find_special_episode(name, season_cache)
            if match is None:
                still_unmatched.append(name)
                continue
            self._attach_special_episode(match, touched_by_fallback, movies.get(name, {}).get("watched_at"))
        self.summary["unmatched"] = still_unmatched
        self.db.commit()
        # same counters/auto-status sync as the main show loop above, scoped
        # to just the handful of entries this fallback touched
        self._sync_progress_for(touched_by_fallback)

    def _special_show_entry(self, found: dict, show_part: str) -> LibraryEntry:
        """The user's entry for the show a special episode belongs to; a show
        this import doesn't track yet is added, like any other new show, so the
        episode has somewhere to attach."""
        db, user_id = self.db, self.user_id
        spec = TitleSpec(MediaType.tv_show, tmdb_id=found["id"], title=found.get("name") or show_part)
        title_row = find_title(db, spec)
        entry = (
            db.query(LibraryEntry).filter_by(user_id=user_id, title_id=title_row.id).first()
            if title_row is not None
            else None
        )
        if entry is None:
            entry = LibraryEntry(
                user_id=user_id, title_id=find_or_create_title(db, spec).id, status=WatchStatus.watching
            )
            db.add(entry)
            db.flush()
            date_latest_status(db, entry.id, None)
        return entry

    def _attach_special_episode(
        self, match: tuple[dict, dict, str], touched: set[int], parsed: datetime | None
    ) -> None:
        found, episode, show_part = match
        entry = self._special_show_entry(found, show_part)
        key = (entry.id, episode["season"], episode["episode"])
        if key not in self.seen:
            self.seen.add(key)
            watched_at, origin = _dated(parsed)
            self.db.add(
                EpisodeWatch(
                    media_item_id=entry.id,
                    season=episode["season"],
                    episode=episode["episode"],
                    watched_at=watched_at,
                    date_origin=origin,
                )
            )
            self.summary["episodes"] += 1
            touched.add(entry.id)

    def _import_lists(self) -> None:
        # lists-prod-lists.csv has one meaningful row per user-created list
        # (type="list") plus a "collection" junk row (type blank, s_key=
        # "collection") that is a redundant summary with free-text fields that
        # are ambiguous to parse safely — it is skipped via the type check below.
        #
        # List identity: reconciled by (user_id, name) so re-running the import
        # merges new items into an existing list rather than creating a duplicate.
        # Resolving an untracked show/movie (listed but never followed/watched)
        # creates a Title row via find_or_create_title but NO LibraryEntry —
        # being in a list is not the same as tracking. ListItem only references
        # Title, not LibraryEntry, so this falls out naturally.
        caches = _ListCaches(_movie_uuids(self.movie_events), {}, {})
        list_rows = read_csv(self.zf, "lists-prod-lists.csv")
        _set(self.user_id, stage="Importing lists", done=0, total=len(list_rows))
        done = 0
        for row in list_rows:
            done += 1
            _set(self.user_id, done=done)
            # Skip the junk/collection metadata row (type is blank or not "list")
            if (row.get("type") or "").strip() != "list":
                continue
            self._import_list_row(row, caches)

    def _import_list_row(self, row: dict, caches: _ListCaches) -> None:
        db, summary = self.db, self.summary
        # Reconcile by (user_id, name): re-import merges items into the
        # existing list rather than creating a second one with the same name.
        lst, _existing = self._get_or_create_list(_list_name(row))
        lock_list_for_add(db, lst)  # the same lock the app's add takes: the cap check below sees every committed add
        existing_items = lst.items
        existing_title_ids: set[int] = {item.title_id for item in existing_items}
        next_pos = max((item.position for item in existing_items), default=-1) + 1
        for obj in _parse_list_objects((row.get("objects") or "").strip()):
            # Each list row's `objects` column is a Go fmt.Sprintf("%v", ...) array
            # of maps — one entry per item in the list. Series items carry a TVDB
            # id; movie items carry only a uuid that caches.uuid_to_movie resolves.
            title_id = self._list_object_title(obj, caches)
            if title_id is None:
                summary["list_items_skipped"] += 1
                continue
            if title_id in existing_title_ids:
                # Item already present in this list (from a prior import
                # run or an earlier object in the same pass); skip silently.
                summary["list_items_skipped"] += 1
                continue
            if len(existing_title_ids) >= MAX_ITEMS_PER_LIST:
                # The same cap the app's own add obeys (routers/lists.py):
                # past it a list can't be reordered any more.
                summary["list_items_skipped"] += 1
                continue
            existing_title_ids.add(title_id)
            db.add(ListItem(list_id=lst.id, title_id=title_id, position=next_pos))
            next_pos += 1
            summary["list_items"] += 1
        db.commit()

    def _get_or_create_list(self, list_name: str) -> tuple[List, list]:
        db, user_id, summary = self.db, self.user_id, self.summary
        lst = db.query(List).filter_by(user_id=user_id, name=list_name).first()
        if lst is not None:
            summary["lists_updated"] += 1
            return lst, db.query(ListItem).filter_by(list_id=lst.id).all()
        lst = List(user_id=user_id, name=list_name)
        db.add(lst)
        db.flush()  # populate lst.id before creating ListItem rows below
        summary["lists"] += 1
        return lst, []

    def _list_object_title(self, obj: dict, caches: _ListCaches) -> int | None:
        obj_type = (obj.get("type") or "").strip()
        if obj_type == "series":
            return self._series_title_id(obj, caches.tvdb_titles)
        if obj_type == "movie":
            return self._movie_title_id(obj, caches)
        return None

    def _series_title_id(self, obj: dict, cache: dict[str, int | None]) -> int | None:
        tvdb_id_str = (obj.get("id") or "").strip()
        if not tvdb_id_str:
            return None
        if tvdb_id_str in cache:
            return cache[tvdb_id_str]
        if tvdb_id_str in self.items_by_tvdb:
            # Show was processed in the show pass; get its title_id
            # from the LibraryEntry (items_by_tvdb stores entry id).
            entry = self.db.get(LibraryEntry, self.items_by_tvdb[tvdb_id_str])
            t_id = entry.title_id if entry else None
        else:
            # Untracked show — create Title only, no LibraryEntry
            t_id = _resolve_list_series(tvdb_id_str, self.db)
        cache[tvdb_id_str] = t_id
        return t_id

    def _movie_title_id(self, obj: dict, caches: _ListCaches) -> int | None:
        movie_info = caches.uuid_to_movie.get((obj.get("uuid") or "").strip())
        if not movie_info:
            # Dead uuid: no matching row in tracking-prod-records.csv
            return None
        m_name, m_year = movie_info
        m_key = normalize_title_key(m_name)
        if m_key in caches.movie_titles:
            return caches.movie_titles[m_key]
        if m_key in self.items_by_movie:
            # Movie was processed in the movie pass; get title_id
            # from its LibraryEntry.
            entry = self.db.get(LibraryEntry, self.items_by_movie[m_key])
            t_id = entry.title_id if entry else None
        else:
            # Untracked movie — create Title only, no LibraryEntry
            t_id = _resolve_list_movie(m_name, m_year, self.db)
        caches.movie_titles[m_key] = t_id
        return t_id

    def _import_comments(self) -> None:
        # The export's user_id column is constant across every row (verified
        # empirically against a real export) — this is only ever the
        # exporting user's own comments, never other users', so importing
        # them needs no per-row author check. Only attached to shows that
        # got matched above (items_by_tvdb): a comment left on a show the
        # user isn't tracking in this run would otherwise force a fresh TMDB
        # match (and possibly a new library entry) just to file a comment.
        #
        # Reply threads (parent_comment_id): a reply is only ever
        # reconstructible when its parent is ALSO one of this user's own
        # comments — i.e. present somewhere else in this same export. A reply
        # whose parent never resolves is dropped rather than imported as a
        # fake root comment: filing it as ordinary commentary on the
        # show/episode would misrepresent what it actually is.
        show_comment_rows = read_csv(self.zf, "show_comment.csv")
        episode_comment_rows = read_csv(self.zf, "episode_comment.csv")
        # Movie comments live in a separate, newer export table that also carries
        # likes/reports mixed in via its own `type` column — only comment/reply
        # rows are real commentary.
        movie_comment_rows = [
            r for r in read_csv(self.zf, "comments-prod-comments.csv") if r.get("type") in ("comment", "reply")
        ]
        self.name_to_tvdb = {r["tv_show_name"]: r["tv_show_id"] for r in self.show_rows if r.get("tv_show_name")}
        jobs = self._comment_jobs(show_comment_rows, episode_comment_rows, movie_comment_rows)
        _set(self.user_id, stage="Importing comments", done=0, total=len(jobs))
        self._write_comments(jobs)

    def _comment_jobs(self, show_rows: list[dict], episode_rows: list[dict], movie_rows: list[dict]) -> list[tuple]:
        jobs = [
            (row.get("id") or "", row.get("parent_comment_id") or "", *self._show_comment_target(row), row)
            for row in show_rows
        ]
        jobs += [
            (row.get("id") or "", row.get("parent_comment_id") or "", *self._episode_comment_target(row), row)
            for row in episode_rows
        ]
        jobs += [
            (row.get("uuid") or "", row.get("parent_uuid") or "", *self._movie_comment_target(row), row)
            for row in movie_rows
        ]
        return jobs

    def _show_comment_target(self, row: dict) -> tuple[int | None, None, None, str]:
        item_id = self.items_by_tvdb.get(row.get("tv_show_id") or "")
        return item_id, None, None, comment_text(row.get("comment"))

    def _episode_comment_target(self, row: dict) -> tuple[int | None, int | None, int | None, str]:
        tvdb_id = self.name_to_tvdb.get(row.get("tv_show_name") or "")
        item_id = self.items_by_tvdb.get(tvdb_id or "")
        text = comment_text(row.get("comment"))
        season = episode_cell(row.get("episode_season_number"))
        episode = episode_cell(row.get("episode_number"))
        if item_id and (season is None or episode is None):
            item_id = None  # matched show, but episode numbers didn't parse — treat as unmatched
        return item_id, season, episode, text

    def _movie_comment_target(self, row: dict) -> tuple[int | None, None, None, str]:
        item_id = self.items_by_movie.get(normalize_title_key(row.get("movie_name") or ""))
        return item_id, None, None, comment_text(row.get("text"))

    def _write_comments(self, jobs: list[tuple]) -> None:
        # tvtime_id_to_comment_id tracks TV Time's own `id` column -> the
        # resulting Renar Comment.id for every comment resolved so far, so a
        # reply can look up its parent even across an arbitrarily deep
        # self-reply chain, in any row order.
        summary, user_id = self.summary, self.user_id
        tvtime_id_to_comment_id: dict[str, int] = {}
        pending: list[tuple[str, str, str, datetime]] = []
        for done, (tvtime_id, parent_tvtime_id, item_id, season, episode, text, row) in enumerate(jobs, 1):
            if done % 100 == 0:
                _set(user_id, done=done)
            created_at = _parse_dt(row.get("created_at")) or datetime.now(UTC)
            if parent_tvtime_id:
                pending.append((tvtime_id, parent_tvtime_id, text, created_at))
                continue
            comment_id, is_new = self._create_root(_CommentTarget(item_id, season, episode, text), created_at)
            if comment_id is None:
                summary["comments_skipped"] += 1
                continue
            if tvtime_id:
                tvtime_id_to_comment_id[tvtime_id] = comment_id
            if is_new:
                summary["comments"] += 1
        self._resolve_pending_replies(pending, tvtime_id_to_comment_id)
        self.db.commit()

    def _resolve_pending_replies(self, pending: list[tuple], tvtime_id_to_comment_id: dict[str, int]) -> None:
        # Retry pending replies until a full pass makes no progress, so a
        # multi-level self-reply chain resolves regardless of row order.
        summary = self.summary
        progress_made = True
        while pending and progress_made:
            progress_made = False
            still_pending = []
            for tvtime_id, parent_tvtime_id, text, created_at in pending:
                parent_comment_id = tvtime_id_to_comment_id.get(parent_tvtime_id)
                if parent_comment_id is None:
                    still_pending.append((tvtime_id, parent_tvtime_id, text, created_at))
                    continue
                comment_id, is_new = self._create_reply(parent_comment_id, text, created_at)
                if comment_id is None:
                    summary["comments_skipped"] += 1
                    continue
                if tvtime_id:
                    tvtime_id_to_comment_id[tvtime_id] = comment_id
                if is_new:
                    summary["comments"] += 1
                progress_made = True
            pending = still_pending
        # Whatever's left replies to a comment that isn't this user's own —
        # can't be attached anywhere without misrepresenting it, so it's
        # dropped rather than filed as a fake root comment.
        summary["comments_skipped"] += len(pending)

    def _existing_root(self, title_id: int, key: tuple[int | None, int | None, str]) -> int | None:
        if title_id not in self._title_comment_cache:
            rows = (
                self.db.query(Comment.id, Comment.season, Comment.episode, Comment.text)
                .filter(Comment.user_id == self.user_id, Comment.title_id == title_id)
                .all()
            )
            self._title_comment_cache[title_id] = {(s, e, t): cid for cid, s, e, t in rows}
        return self._title_comment_cache[title_id].get(key)

    def _existing_reply(self, parent_id: int, text: str) -> int | None:
        if parent_id not in self._reply_comment_cache:
            rows = (
                self.db.query(Comment.id, Comment.text)
                .filter(Comment.user_id == self.user_id, Comment.parent_id == parent_id)
                .all()
            )
            self._reply_comment_cache[parent_id] = {t: cid for cid, t in rows}
        return self._reply_comment_cache[parent_id].get(text)

    def _create_root(self, target: _CommentTarget, created_at: datetime) -> tuple[int | None, bool]:
        if not target.item_id or not target.text:
            return None, False
        item = self.db.get(LibraryEntry, target.item_id)
        if item is None:
            return None, False
        key = (target.season, target.episode, target.text)
        existing = self._existing_root(item.title_id, key)
        if existing is not None:
            return existing, False
        comment = Comment(
            user_id=self.user_id,
            title_id=item.title_id,
            season=target.season,
            episode=target.episode,
            text=target.text,
            created_at=created_at,
        )
        self.db.add(comment)
        self.db.flush()
        self._title_comment_cache.setdefault(item.title_id, {})[key] = comment.id
        return comment.id, True

    def _create_reply(self, parent_comment_id: int, text: str, created_at: datetime) -> tuple[int | None, bool]:
        if not text:
            return None, False
        existing = self._existing_reply(parent_comment_id, text)
        if existing is not None:
            return existing, False
        comment = Comment(
            user_id=self.user_id,
            title_id=None,
            parent_id=parent_comment_id,
            season=None,
            episode=None,
            text=text,
            created_at=created_at,
        )
        self.db.add(comment)
        self.db.flush()
        self._reply_comment_cache.setdefault(parent_comment_id, {})[text] = comment.id
        return comment.id, True

    def _import_rewatches(self) -> None:
        # rewatched_episode.csv has no tv_show_id, only tv_show_name (same as
        # episode_comment.csv), matched the same way via name_to_tvdb. `cpt`
        # is TV Time's own rewatch count for that episode; WatchEvent.
        # rewatch_count (routers/media.py) is a plain COUNT of WatchEvent
        # rows, so importing means topping each episode's row count up to
        # `cpt`, never overwriting it — re-running the import only ever
        # inserts the shortfall, never doubles up.
        rewatch_rows = read_csv(self.zf, "rewatched_episode.csv")
        _set(self.user_id, stage="Importing rewatches", done=0, total=len(rewatch_rows))
        rewatches = _RewatchImport(self.db, self.summary)
        for done, row in enumerate(rewatch_rows, 1):
            if done % 100 == 0:
                _set(self.user_id, done=done)
            rewatches.add(self.items_by_tvdb.get(self.name_to_tvdb.get(row.get("tv_show_name") or "") or ""), row)
        self.db.flush()
        # Home orders by last_watched_at, which the rows above don't set
        restamp_last_watched(self.db, self.user_id)
        self.db.commit()


def run(user_id: int, zip_bytes: bytes) -> None:
    db: Session = SessionLocal()
    summary = _empty_summary()
    try:
        _Import(db, user_id, summary).execute(zip_bytes)
        _set(user_id, stage="Done", finished=True, summary=summary, error=None)
        _mark_job_finished(user_id, None, summary)
        _log.info(
            "TV Time import finished for user_id=%s: %s shows, %s episodes, %s movies, "
            "%s lists (+%s updated, %s items, %s items_skipped), "
            "%s comments, %s rewatches, %s updated, %s skipped, %s errors, %s unmatched",
            user_id,
            summary["shows"],
            summary["episodes"],
            summary["movies"],
            summary["lists"],
            summary["lists_updated"],
            summary["list_items"],
            summary["list_items_skipped"],
            summary["comments"],
            summary["rewatches"],
            summary["updated"],
            summary["skipped"],
            summary["errors"],
            len(summary["unmatched"]),
        )
    except ImportRefusedError as exc:
        _log.warning("TV Time import refused for user_id=%s: %s", user_id, exc)
        _finish_failed(user_id, str(exc), summary)
    except Exception:
        db.rollback()
        _log.exception("TV Time import failed for user_id=%s", user_id)
        # The real exception (which can include file paths, driver internals,
        # or DB error text) goes to the server log above only — callers only
        # ever see a generic message via GET /import/status.
        _finish_failed(user_id, "Import failed due to an internal error. Please try again or contact support.", summary)
    finally:
        db.close()
