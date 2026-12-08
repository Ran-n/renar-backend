#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/07/27 00:00:00.000000
Revised: 2026/12/08 20:49:58.380803

Import a Renar-native export (users/export.py's .7z of profile/library/
comments/social JSON) back into an account — the write side of GDPR Art.
20's data portability, so an account restored after loss (or moved to a
fresh install pointed at an empty database) gets everything back, not just
a document to look at. One of several importers registered in
routers/imports.py's dispatch table (see that module's docstring).

Unlike routers/imports.py's TV Time import, every library row already
carries its own tmdb_id — there is no fuzzy title matching here, so this
runs synchronously per row on one thread rather than fanning out TMDB
lookups across a worker pool.

Merge semantics mirror the TV Time importer throughout: an existing row
never gets clobbered, only filled in where it was empty or extended with
new episode/comment/follow data — so re-running an import (or importing
into an account that already has data) is always safe.

Comment reply threads: this account's own export only contains its own
comments (see export.py), so a reply's parent is only reconstructible when
that parent is ALSO one of this user's own comments present in the same
export (a self-reply chain). A reply to someone else's comment is dropped
rather than guessed at — attaching it to an unrelated row by unverifiable
id coincidence would misrepresent it, and cross-instance ids aren't
comparable at all. Same documented limitation as the TV Time importer.

The export's lists, reviews, rewatches, activity and images are not read back
(users/export.py); of the social side, only `following` and `blocked_users` are:
`followers` records other accounts' choice to follow this one, which isn't
this account's to recreate. Blocks go first, so a follow across a block
(restored or already standing) is skipped instead of undoing it.
"""

# File-size reason: one cohesive unit for now; splitting it is tracked as B29.

import logging
import threading
from collections import Counter
from dataclasses import dataclass
from datetime import UTC, datetime

from pydantic import ValidationError
from sqlalchemy.orm import Session

from ..catalog.progress import caught_up_status, regular_episode_count, show_is_airing
from ..catalog.status_history import date_latest_status, replace_history
from ..catalog.titles import TitleSpec, find_or_create_title, normalize_title_key
from ..catalog.watch_next import restamp_last_watched
from ..constants import MAX_REPLY_DEPTH, MAX_UTC_OFFSET_MINUTES
from ..database import SessionLocal
from ..models import (
    Comment,
    DateOrigin,
    EpisodeWatch,
    Follow,
    LibraryEntry,
    MediaType,
    SeasonRating,
    Title,
    User,
    WatchEvent,
    WatchPlace,
    WatchStatus,
)
from ..schemas import PremiumStyleUpdate, ProfileUpdate
from ..social.blocks import block_user, blocked_pair_ids
from ..tmdb.tmdb_store import refresh_title_details
from ..tmdb.watch_providers import ensure_provider
from . import archive_reader, import_jobs, import_progress
from .import_limits import (
    MAX_IMPORT_REWATCHES,
    ImportRefusedError,
    comment_text,
    episode_number,
    load_json,
    log_dropped,
    plain_text,
    title_name,
    tmdb_id_value,
    valid_rating,
    year_value,
)

_log = logging.getLogger(__name__)

KIND = "renar"
LABEL = "Renar"

# No TMDB matching happens here (every row already carries its own tmdb_id),
# so a run is cheap compared to the TV Time importer — a larger budget of
# concurrent runs is safe. Independent from other registered importers'
# budgets; see routers/imports.py's docstring.
MAX_CONCURRENT_IMPORTS = 5
_slots = threading.Semaphore(MAX_CONCURRENT_IMPORTS)

_progress: dict[int, dict] = {}
# Guards per-user running state so concurrent POST /import requests for the
# same user can't both slip through the is_running check (which reads
# _progress) before either calls start_job (which writes _progress).
_user_lock = threading.Lock()
_active_users: set[int] = set()


def detect(data: bytes) -> bool:
    """A Renar export is a 7z archive containing profile.json (see
    users/export.py) — distinctive enough that no other importer could
    plausibly produce a file matching this."""
    try:
        return archive_reader.holds(data, "profile.json")
    except ImportRefusedError:
        return False


def acquire_slot() -> bool:
    return _slots.acquire(blocking=False)


def release_slot() -> None:
    _slots.release()


# Settings restored verbatim onto the importing account. Deliberately
# excludes username/email/is_premium/verified/created_at/last_active_at/
# exported_at — those are identity or account-state facts, not preferences,
# and an old export shouldn't be able to downgrade e.g. a currently-premium
# account back to free.
_PROFILE_FIELDS = (
    "language",
    "show_original_titles",
    "theme",
    "home_hero_enabled",
    "home_on_launch",
    "home_progress_style",
    "home_season_color",
    "home_series_color",
    "countdown_colors",
    "status_colors",
    "episode_label_style",
    "ring_color",
    "name_color",
)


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


def _set(user_id: int, **kw) -> None:
    import_progress.update(_progress, user_id, **kw)


def _mark_job_started(user_id: int) -> None:
    import_jobs.write_job(KIND, user_id, finished=False, error=None, summary=None)


def _mark_job_finished(user_id: int, error: str | None, summary: dict | None) -> None:
    import_jobs.write_job(KIND, user_id, finished=True, error=error, summary=summary)


def _parse_iso(value: object) -> datetime | None:
    if not value:
        return None
    try:
        return datetime.fromisoformat(value)
    except TypeError, ValueError:
        return None


# The only archive members read; everything else is left packed.
_MEMBERS = ("profile.json", "library.json", "comments.json", "social.json")


def _valid_setting(field: str, value: object) -> object:
    """`value` as the profile/style endpoints would store it, None when they
    would refuse it: an export can be hand-edited or from another version."""
    schema = ProfileUpdate if field in ProfileUpdate.model_fields else PremiumStyleUpdate
    try:
        checked = getattr(schema.model_validate({field: value}), field)
    except ValidationError:
        _log.info("import: profile setting %s skipped, not a valid value", field)
        return None
    if isinstance(checked, dict):
        return {key: color for key, color in checked.items() if color is not None}
    return checked


def _apply_profile(user: User, profile: dict) -> None:
    for field in _PROFILE_FIELDS:
        value = _valid_setting(field, profile.get(field))
        if value is not None:
            setattr(user, field, value)


def _rating(row: dict, dropped: Counter[str]) -> int | None:
    """The row's rating. It comes straight from a file, not a validated API
    request: a corrupted, hand-edited or foreign-version export could carry
    anything."""
    rating = valid_rating(row.get("rating"))
    if rating is None and row.get("rating") is not None:
        dropped["ratings outside 1-100"] += 1
    return rating


def _reconcile_library_entry(entry: LibraryEntry, incoming: dict) -> bool:
    """Fill gaps on an already-tracked entry; never overwrite what's there."""
    changed = False
    if incoming.get("is_favorite") and not entry.is_favorite:
        entry.is_favorite = True
        changed = True
    rating, notes = valid_rating(incoming.get("rating")), plain_text(incoming.get("notes"))
    if entry.rating is None and rating is not None:
        entry.rating = rating
        changed = True
    if not entry.notes and notes:
        entry.notes = notes
        changed = True
    return changed


def _sync_progress(item: LibraryEntry, db: Session) -> None:
    if item.status == WatchStatus.completed and show_is_airing(item.title_ref):
        # an export from before airing shows stopped auto-completing (see
        # catalog/progress.py) — an airing show is in progress, not finished
        item.status = WatchStatus.watching
    watches = db.query(EpisodeWatch).filter(EpisodeWatch.media_item_id == item.id).all()
    if not watches:
        return
    item.episodes_watched = len(watches)
    last = max(watches, key=lambda w: (w.season, w.episode))
    item.current_season, item.current_episode = last.season, last.episode
    if (
        item.total_episodes
        and regular_episode_count(watches) >= item.total_episodes
        and item.status not in (WatchStatus.dropped, WatchStatus.paused)
    ):
        item.status = caught_up_status(item)


# A file's status history is read as far as this many rows; the export writes
# one row per status change, so a real library stays far below it.
MAX_STATUS_HISTORY_ROWS = 500


def _status_history_rows(row: dict, status: WatchStatus) -> list[tuple[WatchStatus, datetime | None]]:
    """The status rows to store for a new entry, oldest first. The export
    writes them newest first, dateless row last; a file without the key gets
    one dateless row for the entry's status. Unknown statuses are skipped and
    logged; an unreadable date keeps its row, dateless, and is logged."""
    history = row.get("status_history")
    if not isinstance(history, list) or not history:
        return [(status, None)]
    rows: list[tuple[WatchStatus, datetime | None]] = []
    for raw in history[:MAX_STATUS_HISTORY_ROWS]:
        try:
            row_status = WatchStatus(raw["status"])
        except (KeyError, TypeError, ValueError):
            _log.info("status history row with an unknown status skipped: %r", raw)
            continue
        changed_at = _parse_iso(raw.get("changed_at")) if isinstance(raw, dict) else None
        if changed_at is not None and changed_at.tzinfo is None:
            changed_at = changed_at.replace(tzinfo=UTC)
        if raw.get("changed_at") and changed_at is None:
            _log.info("status history row with an unreadable date kept without one: %r", raw)
        rows.append((row_status, changed_at))
    return list(reversed(rows)) or [(status, None)]


def _utc_offset(value: object) -> int | None:
    """A watch's offset from UTC from the file, or None when it is missing or
    outside -840..840 (the same range the server accepts, item 59)."""
    if isinstance(value, bool) or not isinstance(value, int):
        return None
    return value if -MAX_UTC_OFFSET_MINUTES <= value <= MAX_UTC_OFFSET_MINUTES else None


def _origin(value: object) -> DateOrigin | None:
    """A watch's date origin from the file; None when unknown or not one of ours."""
    try:
        return DateOrigin(value)
    except ValueError, TypeError:
        return None


def _place(value: object) -> WatchPlace | None:
    try:
        return WatchPlace(value)
    except (ValueError, TypeError):
        return None


def _place_and_service(db: Session, row: dict, dropped: Counter[str]) -> tuple[WatchPlace | None, int | None]:
    """A watch's place and streaming service from the file (item 66). A service the
    server doesn't know is added with the file's name when TMDB lists its id; when TMDB
    doesn't (or can't be asked), the watch's place becomes "other" and the count says so."""
    if row.get("place") is None:
        return None, None
    place = _place(row.get("place"))
    if place is None:
        dropped["watch places not understood"] += 1
        return None, None
    if place != WatchPlace.streaming:
        return place, None
    provider_id = row.get("provider_id")
    if isinstance(provider_id, bool) or not isinstance(provider_id, int) or provider_id < 1:
        dropped["streaming watches without a usable service"] += 1
        return WatchPlace.other, None
    name = row.get("provider_name") if isinstance(row.get("provider_name"), str) else ""
    if ensure_provider(db, provider_id, name) is None:
        dropped["watches on a service TMDB does not list"] += 1
        return WatchPlace.other, None
    return place, provider_id


def _import_watch_events(db: Session, item_id: int, rows: list, *, dropped: Counter[str]) -> int:
    """Add the export's watch events the entry doesn't have yet and return how
    many. An event is the same when entry, season, episode and watched_at are,
    counted as a multiset: the n-th file row with one key is added only when the
    entry has fewer than n events with it. So importing the same file twice adds
    nothing, and two watches the file holds at the same moment (TV Time stamps a
    rewatch without its own date with the first watch's) both survive. A film's
    event has no season or episode. At most MAX_IMPORT_REWATCHES are added per
    import. No commit."""
    existing = Counter(
        tuple(row)
        for row in db.query(WatchEvent.season, WatchEvent.episode, WatchEvent.watched_at).filter(
            WatchEvent.media_item_id == item_id
        )
    )
    in_file: Counter[tuple] = Counter()
    added = 0
    for row in _dicts(rows):
        if added >= MAX_IMPORT_REWATCHES:
            dropped["watch events over the import limit"] += 1
            break
        key = _event_key(row, dropped)
        if key is None:
            continue
        in_file[key] += 1
        if in_file[key] <= existing[key]:
            continue
        db.add(WatchEvent(media_item_id=item_id, **_event_fields(db, row, key, dropped=dropped)))
        added += 1
    return added


def _event_key(row: dict, dropped: Counter[str]) -> tuple | None:
    """(season, episode, watched_at) of an exported watch event, both numbers
    None for a film's; None (and counted in ``dropped``) when a number or the
    date is unusable. A date without a time zone is UTC."""
    season, episode = row.get("season"), row.get("episode")
    if season is None and episode is None:
        season_no = episode_no = None
    else:
        season_no, episode_no = episode_number(season), episode_number(episode)
        if season_no is None or episode_no is None:
            dropped["watch events without a usable number"] += 1
            return None
    watched_at = _parse_iso(row.get("watched_at"))
    if watched_at is None:
        dropped["watch events without a date"] += 1
        return None
    if watched_at.tzinfo is None:
        watched_at = watched_at.replace(tzinfo=UTC)
    return season_no, episode_no, watched_at


def _event_fields(db: Session, row: dict, key: tuple, *, dropped: Counter[str]) -> dict:
    """The columns of the WatchEvent an exported row makes, beside its entry."""
    season_no, episode_no, watched_at = key
    place, provider_id = _place_and_service(db, row, dropped)
    return {
        "season": season_no,
        "episode": episode_no,
        "watched_at": watched_at,
        "rating": _rating(row, dropped),
        "is_initial": True if row.get("is_first_watch") is True else None,
        "utc_offset_minutes": _utc_offset(row.get("utc_offset_minutes")),
        "date_origin": _origin(row.get("date_origin")),
        "place": place,
        "provider_id": provider_id,
    }


def _import_episode_watches(db: Session, item_id: int, rows: list, *, dropped: Counter[str]) -> int:
    """Add the export's episode watches the entry doesn't have yet and return
    how many. No commit."""
    seen = {
        (season, episode)
        for season, episode in db.query(EpisodeWatch.season, EpisodeWatch.episode).filter(
            EpisodeWatch.media_item_id == item_id
        )
    }
    before = len(seen)
    for row in _dicts(rows):
        key = (episode_number(row.get("season")), episode_number(row.get("episode")))
        if None in key:
            dropped["episode watches without a usable number"] += 1
            continue
        if key in seen:
            continue
        seen.add(key)
        place, provider_id = _place_and_service(db, row, dropped)
        db.add(
            EpisodeWatch(
                media_item_id=item_id,
                season=key[0],
                episode=key[1],
                rating=_rating(row, dropped),
                watched_at=_parse_iso(row.get("watched_at")) or datetime.now(UTC),
                utc_offset_minutes=_utc_offset(row.get("utc_offset_minutes")),
                date_origin=_origin(row.get("date_origin")),
                place=place,
                provider_id=provider_id,
            )
        )
    return len(seen) - before


def _import_season_ratings(db: Session, item_id: int, rows: list, *, dropped: Counter[str]) -> None:
    """Add the export's season grades the account doesn't have yet. An
    existing grade wins (same "never overwrite" rule as the entry's own
    rating); a malformed row is skipped. No commit."""
    seen = {s for (s,) in db.query(SeasonRating.season).filter(SeasonRating.media_item_id == item_id)}
    for row in _dicts(rows):
        season, rating = episode_number(row.get("season")), valid_rating(row.get("rating"))
        if season is None or rating is None:
            dropped["season ratings without a usable season or rating"] += 1
            continue
        if season in seen:
            continue
        seen.add(season)
        db.add(SeasonRating(media_item_id=item_id, season=season, rating=rating))


class _LibraryIndex:
    """The user's entries by TMDB id and by name, to find the one an export
    row belongs to. A name alone only decides when one side has no TMDB id:
    two titles with different ids may share a name (a remake), and merging
    them would lose one."""

    def __init__(self, db: Session, user_id: int):
        self._by_tmdb: dict[tuple[str, int], int] = {}
        self._by_name: dict[tuple[str, str], int] = {}
        self._unmatched_by_name: dict[tuple[str, str], int] = {}
        rows = (
            db.query(LibraryEntry.id, Title)
            .join(Title, LibraryEntry.title_id == Title.id)
            .filter(LibraryEntry.user_id == user_id)
        )
        for entry_id, title in rows:
            self.add(entry_id, title)

    def add(self, entry_id: int, title: Title) -> None:
        kind = title.media_type.value
        name = (kind, title.title_key or normalize_title_key(title.title))
        self._by_name[name] = entry_id
        if title.tmdb_id:
            self._by_tmdb[kind, title.tmdb_id] = entry_id
        else:
            self._unmatched_by_name[name] = entry_id

    def find(self, kind: MediaType, tmdb_id: int | None, name: str) -> int | None:
        key = (kind.value, normalize_title_key(name))
        if not tmdb_id:
            return self._by_name.get(key)
        return self._by_tmdb.get((kind.value, tmdb_id)) or self._unmatched_by_name.get(key)


def _dicts(rows: object) -> list[dict]:
    """`rows` with anything that isn't an object turned into an empty one,
    which no reader finds a usable value in (so it is counted as dropped)."""
    return [row if isinstance(row, dict) else {} for row in rows] if isinstance(rows, list) else []


def _row_kind(row: object) -> tuple[MediaType, WatchStatus] | None:
    """The row's media type and status, None when either is missing or unknown."""
    try:
        return MediaType(row["media_type"]), WatchStatus(row["status"])
    except KeyError, TypeError, ValueError:
        return None


@dataclass(frozen=True)
class _LibraryRow:
    """One library row of the export, read into the values its entry needs."""

    row: dict
    media_type: MediaType
    status: WatchStatus
    name: str | None
    tmdb_id: int | None
    rating: int | None


class _LibraryImport:
    """The state of one library import pass: the index of entries the user
    already tracks, and what the pass has touched."""

    def __init__(self, db: Session, user_id: int, summary: dict) -> None:
        self.db = db
        self.user_id = user_id
        self.summary = summary
        self.index = _LibraryIndex(db, user_id)
        self.touched_items: set[int] = set()
        self.dropped: Counter[str] = Counter()

    def run(self, rows: list[dict]) -> None:
        for n, row in enumerate(rows, 1):
            if n % 50 == 0:
                _set(self.user_id, done=n)
            self._import_row(row)
        log_dropped(self.user_id, "library", self.dropped)
        self._sync_touched()

    def _import_row(self, row: dict) -> None:
        kind = _row_kind(row)
        if kind is None:
            self.dropped["rows without a known media type and status"] += 1
            self.summary["library_skipped"] += 1
            return
        media_type, status = kind
        name, tmdb_id = title_name(row.get("title")), tmdb_id_value(row.get("tmdb_id"))
        item_id = self.index.find(media_type, tmdb_id, name)
        library_row = _LibraryRow(row, media_type, status, name, tmdb_id, _rating(row, self.dropped))
        if item_id is None:
            item_id = self._add_entry(library_row)
        elif not self._reconcile_existing(item_id, row):
            return
        added = _import_episode_watches(self.db, item_id, row.get("episode_watches"), dropped=self.dropped)
        if added:
            self.touched_items.add(item_id)
            self.summary["episodes"] += added
        _import_watch_events(self.db, item_id, row.get("watch_events"), dropped=self.dropped)
        _import_season_ratings(self.db, item_id, row.get("season_ratings"), dropped=self.dropped)
        self.db.commit()

    def _add_entry(self, item: _LibraryRow) -> int:
        title = find_or_create_title(
            self.db,
            TitleSpec(item.media_type, tmdb_id=item.tmdb_id, title=item.name, year=year_value(item.row.get("year"))),
        )
        refresh_title_details(self.db, title)
        entry = LibraryEntry(
            user_id=self.user_id,
            title_id=title.id,
            status=item.status,
            rating=item.rating,
            notes=plain_text(item.row.get("notes")) or None,
            is_favorite=bool(item.row.get("is_favorite")),
        )
        self.db.add(entry)
        self.db.flush()
        replace_history(self.db, entry.id, _status_history_rows(item.row, item.status))
        self.index.add(entry.id, title)
        self.summary["library_entries"] += 1
        return entry.id

    def _reconcile_existing(self, item_id: int, row: dict) -> bool:
        """Merge the row into an entry the user already has. False when the
        entry was deleted since the index was built: nothing is left to fill
        in, and its watches would point at no entry."""
        entry = self.db.get(LibraryEntry, item_id, with_for_update=True)
        if entry is None:
            _log.info("library entry id=%s deleted during import; skipping its row", item_id)
            self.summary["library_skipped"] += 1
            return False
        if _reconcile_library_entry(entry, row):
            self.summary["library_updated"] += 1
            self.touched_items.add(item_id)
        else:
            self.summary["library_skipped"] += 1
        return True

    def _sync_touched(self) -> None:
        for item_id in self.touched_items:
            item = self.db.get(LibraryEntry, item_id, with_for_update=True)
            if item is not None:
                before = item.status
                _sync_progress(item, self.db)
                if item.status != before:
                    date_latest_status(self.db, item.id, None)  # a status the sync set has no known moment
            self.db.commit()


def _import_library(db: Session, user_id: int, rows: list[dict], *, summary: dict) -> None:
    """Each existing row is locked (`with_for_update`) and committed
    individually rather than batched into one transaction spanning the whole
    file. Every row already carries a full field snapshot read from this
    same `entry` object just before mutating it, so without a row lock, two
    concurrent reconciles of the same entry (e.g. this import racing the TV
    Time importer, or a second run of this same import) would each read the
    pre-change row, compute their own merge, and whichever commits last
    would silently discard the other's already-committed fields — a lost
    update, not just a "which one wins" tie. Locking serializes the two
    reconciles so the second one reads the first's committed result before
    merging on top of it. Mirrors `tvtime_import.py`'s `_upsert_library_entry`.
    """
    _set(user_id, stage="Importing library", done=0, total=len(rows))
    _LibraryImport(db, user_id, summary).run(rows)


def _comment_media_type(row: dict) -> MediaType | None:
    """The root comment's media type, None when it is unknown or the episode
    it names isn't one: the comment would land on the wrong thread."""
    for field in ("season", "episode"):
        if row.get(field) is not None and episode_number(row[field]) is None:
            return None
    try:
        return MediaType(row.get("media_type"))
    except ValueError:
        return None


class _CommentImport:
    """One export's comments into ``user_id``'s account: roots first, then
    replies in as many passes as their nesting needs. Each comment's depth is
    tracked so an imported thread stops where a posted one would
    (MAX_REPLY_DEPTH): deeper replies would never be shown."""

    def __init__(self, db: Session, user_id: int, summary: dict):
        self.db, self.user_id, self.summary = db, user_id, summary
        self.dropped: Counter[str] = Counter()
        self.new_id: dict[object, int] = {}  # the export's comment id -> this server's
        self.depth: dict[int, int] = {}  # this server's comment id -> its depth (root 0)
        self.too_deep: set[object] = set()  # export ids cut at the depth cap, with their replies
        self.skipped: set[object] = set()  # export ids dropped for their own content, with their replies
        self.done = 0

    def tick(self) -> None:
        self.done += 1
        if self.done % 100 == 0:
            _set(self.user_id, done=self.done)

    def skip(self, reason: str, count: int = 1) -> None:
        self.dropped[reason] += count
        self.summary["comments_skipped"] += count

    def _existing(self, *conditions) -> int | None:
        # limit 1: the same text may have been posted twice
        return self.db.query(Comment.id).filter(Comment.user_id == self.user_id, *conditions).limit(1).scalar()

    def _add(self, row: dict, depth: int, **fields) -> None:
        comment = Comment(
            user_id=self.user_id, created_at=_parse_iso(row.get("created_at")) or datetime.now(UTC), **fields
        )
        self.db.add(comment)
        self.db.flush()
        self.keep(row, comment.id, depth)
        self.summary["comments"] += 1

    def keep(self, row: dict, comment_id: int, depth: int) -> None:
        self.new_id[row.get("id")] = comment_id
        self.depth[comment_id] = depth

    def root(self, row: dict) -> None:
        media_type, text, name = _comment_media_type(row), comment_text(row.get("text")), title_name(row.get("title"))
        if media_type is None or not name or not text:
            self.skip_content(row, "comments without a usable title, text or episode")
            return
        title = find_or_create_title(
            self.db, TitleSpec(media_type, tmdb_id=tmdb_id_value(row.get("tmdb_id")), title=name)
        )
        season, episode = episode_number(row.get("season")), episode_number(row.get("episode"))
        same = (Comment.title_id == title.id, Comment.season == season, Comment.episode == episode)
        existing = self._existing(*same, Comment.text == text)
        if existing is not None:
            self.keep(row, existing, 0)
            return
        self._add(row, 0, title_id=title.id, season=season, episode=episode, text=text)

    def reply(self, row: dict, parent_id: int) -> None:
        text = comment_text(row.get("text"))
        depth = self.depth[parent_id] + 1
        if not text:
            self.skip_content(row, "replies without text")
        elif depth >= MAX_REPLY_DEPTH:
            self.cut_too_deep(row)
        elif (existing := self._existing(Comment.parent_id == parent_id, Comment.text == text)) is not None:
            self.keep(row, existing, depth)
        else:
            self._add(row, depth, title_id=None, parent_id=parent_id, season=None, episode=None, text=text)

    def skip_content(self, row: dict, reason: str) -> None:
        """Drop a comment for its own content; its replies are dropped with it."""
        self.skipped.add(row.get("id"))
        self.skip(reason)

    def cut_too_deep(self, row: dict) -> None:
        self.too_deep.add(row.get("id"))
        self.skip("replies nested deeper than a thread shows")

    def replies(self, pending: list[dict]) -> list[dict]:
        """Attach every reply whose parent is in; the rest wait for the next
        pass. Returns the replies no pass could place: those whose parent was
        never imported, since a parent dropped on purpose drops them with it."""
        while pending:
            waiting = []
            for row in pending:
                self.tick()
                if not self._place_reply(row):
                    waiting.append(row)
            if len(waiting) == len(pending):
                return waiting
            pending = waiting
        return []

    def _place_reply(self, row: dict) -> bool:
        """Place one reply. False when its parent isn't imported yet."""
        parent_id = self.new_id.get(row["parent_id"])
        if row["parent_id"] in self.too_deep:
            self.cut_too_deep(row)
        elif parent_id is None and row["parent_id"] in self.skipped:
            # only a parent that was never imported: an export id shared with a kept comment is placed
            self.skip_content(row, "replies to a comment that was skipped")
        elif parent_id is None:
            return False
        else:
            self.reply(row, parent_id)
        return True


def _import_comments(db: Session, user_id: int, rows: list[dict], *, summary: dict) -> None:
    _set(user_id, stage="Importing comments", done=0, total=len(rows))
    rows = _dicts(rows)
    job = _CommentImport(db, user_id, summary)
    for row in rows:
        if row.get("parent_id") is None:
            job.tick()
            job.root(row)
    # What no pass placed replies to a comment outside this export (someone
    # else's): it can't be attached without misrepresenting it.
    if orphans := job.replies([row for row in rows if row.get("parent_id") is not None]):
        job.skip("replies to a comment outside the export", len(orphans))
    log_dropped(user_id, "comments", job.dropped)
    db.commit()


def _account_id(db: Session, username: object) -> int | None:
    name = plain_text(username)
    return db.query(User.id).filter(User.username == name).scalar() if name else None


def _import_blocks(db: Session, user_id: int, social: dict, *, summary: dict) -> None:
    """Re-apply the export's block list. Losing it would quietly put blocked
    people back in view, so it is restored like any other own decision."""
    dropped: Counter[str] = Counter()
    for entry in _dicts(social.get("blocked_users")):
        target = _account_id(db, entry.get("username"))
        if target is None or target == user_id:
            dropped["blocks of an account that is gone, renamed or the user's own"] += 1
            continue
        if block_user(db, user_id, target):
            summary["blocks"] += 1
    log_dropped(user_id, "block list", dropped)


def _import_social(db: Session, user_id: int, social: dict, *, summary: dict) -> None:
    _import_blocks(db, user_id, social, summary=summary)
    blocked = blocked_pair_ids(db, user_id)
    following = social.get("following")
    following = following if isinstance(following, list) else []
    followed = {i for (i,) in db.query(Follow.followed_id).filter(Follow.follower_id == user_id)}
    dropped: Counter[str] = Counter()
    _set(user_id, stage="Restoring follows", done=0, total=len(following))
    for n, username in enumerate(following, 1):
        if n % 50 == 0:
            _set(user_id, done=n)
        target = _account_id(db, username)
        if target is None or target == user_id or target in blocked:
            dropped["follows of an account that is gone, renamed, blocked or the user's own"] += 1
            summary["follows_skipped"] += 1
            continue
        if target in followed:
            summary["follows_skipped"] += 1
            continue
        followed.add(target)
        db.add(Follow(follower_id=user_id, followed_id=target))
        summary["follows"] += 1
    log_dropped(user_id, "follows", dropped)
    db.commit()


def _finish_failed(user_id: int, error: str, summary: dict) -> None:
    _set(user_id, stage="Failed", finished=True, error=error, summary=summary)
    _mark_job_finished(user_id, error, summary)


def abandon_job(user_id: int, error: str) -> None:
    """Record a claimed job whose worker never ran as failed: no longer reported
    as running, and not left unfinished in the database."""
    _finish_failed(user_id, error, _empty_summary())


def _empty_summary() -> dict:
    return {
        "library_entries": 0,
        "library_updated": 0,
        "library_skipped": 0,
        "episodes": 0,
        "comments": 0,
        "comments_skipped": 0,
        "follows": 0,
        "follows_skipped": 0,
        "blocks": 0,
    }


def _import_archive(db: Session, user_id: int, archive_bytes: bytes, *, summary: dict) -> None:
    members = archive_reader.read(archive_bytes, _MEMBERS)
    profile = load_json(members, "profile.json") or {}
    library = load_json(members, "library.json") or []
    comments = load_json(members, "comments.json") or []
    social = load_json(members, "social.json") or {}

    _set(user_id, stage="Restoring profile settings", done=0, total=0)
    user = db.get(User, user_id)
    _apply_profile(user, profile)
    db.commit()

    _import_library(db, user_id, library, summary=summary)
    # Home orders by last_watched_at, which the library rows don't carry
    restamp_last_watched(db, user_id)
    db.commit()
    _import_comments(db, user_id, comments, summary=summary)
    _import_social(db, user_id, social, summary=summary)


def _log_finished(user_id: int, summary: dict) -> None:
    _log.info(
        "Renar-export import finished for user_id=%s: %s library entries, %s episodes, %s comments, %s follows",
        user_id,
        summary["library_entries"],
        summary["episodes"],
        summary["comments"],
        summary["follows"],
    )


def run(user_id: int, archive_bytes: bytes) -> None:
    db: Session = SessionLocal()
    summary = _empty_summary()
    try:
        _import_archive(db, user_id, archive_bytes, summary=summary)
        _set(user_id, stage="Done", finished=True, summary=summary, error=None)
        _mark_job_finished(user_id, None, summary)
        _log_finished(user_id, summary)
    except ImportRefusedError as exc:
        _log.warning("Renar-export import refused for user_id=%s: %s", user_id, exc)
        _finish_failed(user_id, str(exc), summary)
    except Exception:
        db.rollback()
        _log.exception("Renar-export import failed for user_id=%s", user_id)
        _finish_failed(user_id, "Import failed due to an internal error. Please try again or contact support.", summary)
    finally:
        db.close()
