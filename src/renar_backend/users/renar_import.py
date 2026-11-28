#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/07/27 00:00:00.000000
Revised: 2026/11/25 14:41:19.639921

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

import logging
import threading
from collections import Counter
from datetime import UTC, datetime

from pydantic import ValidationError
from sqlalchemy.orm import Session

from ..catalog.progress import caught_up_status, regular_episode_count, show_is_airing
from ..catalog.titles import find_or_create_title, normalize_title_key
from ..catalog.watch_next import restamp_last_watched
from ..database import SessionLocal
from ..models import (
    Comment,
    EpisodeWatch,
    Follow,
    ImportJob,
    LibraryEntry,
    MediaType,
    SeasonRating,
    Title,
    User,
    WatchStatus,
)
from ..schemas import PremiumStyleUpdate, ProfileUpdate
from ..social.blocks import block_user, blocked_pair_ids
from ..tmdb.tmdb_store import refresh_title_details
from . import archive_reader, import_progress
from .import_limits import (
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
    start_job(user_id)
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
    _mark_job(user_id, finished=False, error=None, summary=None)


def _set(user_id: int, **kw) -> None:
    import_progress.update(_progress, user_id, **kw)


def _mark_job(user_id: int, *, finished: bool, error: str | None = None, summary: dict | None = None) -> None:
    db = SessionLocal()
    try:
        job = db.get(ImportJob, (user_id, KIND))
        if job is None:
            job = ImportJob(user_id=user_id, kind=KIND)
            db.add(job)
        job.finished = finished
        job.error = error
        job.summary = summary
        db.commit()
    except Exception:
        db.rollback()
        _log.warning("Failed to persist renar-export import job state for user_id=%s", user_id, exc_info=True)
    finally:
        db.close()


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


def _import_episode_watches(db: Session, item_id: int, rows: list, dropped: Counter[str]) -> int:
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
        db.add(
            EpisodeWatch(
                media_item_id=item_id,
                season=key[0],
                episode=key[1],
                rating=_rating(row, dropped),
                watched_at=_parse_iso(row.get("watched_at")) or datetime.now(UTC),
            )
        )
    return len(seen) - before


def _import_season_ratings(db: Session, item_id: int, rows: list, dropped: Counter[str]) -> None:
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


def _import_library(db: Session, user_id: int, rows: list[dict], summary: dict) -> None:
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
    index = _LibraryIndex(db, user_id)
    _set(user_id, stage="Importing library", done=0, total=len(rows))
    touched_items: set[int] = set()
    dropped: Counter[str] = Counter()
    for n, row in enumerate(rows, 1):
        if n % 50 == 0:
            _set(user_id, done=n)
        kind = _row_kind(row)
        if kind is None:
            dropped["rows without a known media type and status"] += 1
            summary["library_skipped"] += 1
            continue
        media_type, status = kind
        name, tmdb_id = title_name(row.get("title")), tmdb_id_value(row.get("tmdb_id"))
        item_id = index.find(media_type, tmdb_id, name)

        rating = _rating(row, dropped)
        if item_id is None:
            title = find_or_create_title(db, media_type, tmdb_id, name, year=year_value(row.get("year")))
            refresh_title_details(db, title)
            entry = LibraryEntry(
                user_id=user_id,
                title_id=title.id,
                status=status,
                rating=rating,
                notes=plain_text(row.get("notes")) or None,
                is_favorite=bool(row.get("is_favorite")),
            )
            db.add(entry)
            db.flush()
            item_id = entry.id
            index.add(item_id, title)
            summary["library_entries"] += 1
        else:
            entry = db.get(LibraryEntry, item_id, with_for_update=True)
            if entry is None:
                # deleted by the user since the index was built: nothing
                # left to fill in, and its watches would point at no entry
                _log.info("library entry id=%s deleted during import; skipping its row", item_id)
                summary["library_skipped"] += 1
                continue
            if _reconcile_library_entry(entry, row):
                summary["library_updated"] += 1
                touched_items.add(item_id)
            else:
                summary["library_skipped"] += 1

        added = _import_episode_watches(db, item_id, row.get("episode_watches"), dropped)
        if added:
            touched_items.add(item_id)
            summary["episodes"] += added
        _import_season_ratings(db, item_id, row.get("season_ratings"), dropped)
        db.commit()
    log_dropped(user_id, "library", dropped)

    for item_id in touched_items:
        item = db.get(LibraryEntry, item_id, with_for_update=True)
        if item is not None:
            _sync_progress(item, db)
        db.commit()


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


def _import_comments(db: Session, user_id: int, rows: list[dict], summary: dict) -> None:
    _set(user_id, stage="Importing comments", done=0, total=len(rows))
    dropped: Counter[str] = Counter()
    rows = _dicts(rows)
    roots = [c for c in rows if c.get("parent_id") is None]
    replies = [c for c in rows if c.get("parent_id") is not None]
    orig_to_new: dict[int, int] = {}

    def _existing_root(title_id: int, season: int | None, episode: int | None, text: str) -> int | None:
        return (
            db.query(Comment.id)
            .filter(
                Comment.user_id == user_id,
                Comment.title_id == title_id,
                Comment.season == season,
                Comment.episode == episode,
                Comment.text == text,
            )
            .limit(1)  # the same text may have been posted twice
            .scalar()
        )

    def _existing_reply(parent_id: int, text: str) -> int | None:
        return (
            db.query(Comment.id)
            .filter(Comment.user_id == user_id, Comment.parent_id == parent_id, Comment.text == text)
            .limit(1)
            .scalar()
        )

    done = 0
    for c in roots:
        done += 1
        if done % 100 == 0:
            _set(user_id, done=done)
        media_type, text = _comment_media_type(c), comment_text(c.get("text"))
        name = title_name(c.get("title"))
        if media_type is None or not name or not text:
            dropped["comments without a usable title, text or episode"] += 1
            summary["comments_skipped"] += 1
            continue
        title = find_or_create_title(db, media_type, tmdb_id_value(c.get("tmdb_id")), name)
        season, episode = episode_number(c.get("season")), episode_number(c.get("episode"))
        existing = _existing_root(title.id, season, episode, text)
        if existing is not None:
            orig_to_new[c.get("id")] = existing
            continue
        comment = Comment(
            user_id=user_id,
            title_id=title.id,
            season=season,
            episode=episode,
            text=text,
            created_at=_parse_iso(c.get("created_at")) or datetime.now(UTC),
        )
        db.add(comment)
        db.flush()
        orig_to_new[c.get("id")] = comment.id
        summary["comments"] += 1

    pending = replies
    progress_made = True
    while pending and progress_made:
        progress_made = False
        still_pending = []
        for c in pending:
            done += 1
            if done % 100 == 0:
                _set(user_id, done=done)
            parent_new_id = orig_to_new.get(c["parent_id"])
            if parent_new_id is None:
                still_pending.append(c)
                continue
            text = comment_text(c.get("text"))
            existing = _existing_reply(parent_new_id, text) if text else None
            if existing is not None:
                orig_to_new[c.get("id")] = existing
            elif text:
                comment = Comment(
                    user_id=user_id,
                    title_id=None,
                    parent_id=parent_new_id,
                    season=None,
                    episode=None,
                    text=text,
                    created_at=_parse_iso(c.get("created_at")) or datetime.now(UTC),
                )
                db.add(comment)
                db.flush()
                orig_to_new[c.get("id")] = comment.id
                summary["comments"] += 1
            else:
                dropped["replies without text"] += 1
                summary["comments_skipped"] += 1
            progress_made = True
        pending = still_pending
    # Whatever's left replies to a comment outside this export (someone
    # else's) — can't be attached without misrepresenting it.
    if pending:
        dropped["replies to a comment outside the export"] = len(pending)
    summary["comments_skipped"] += len(pending)
    log_dropped(user_id, "comments", dropped)
    db.commit()


def _account_id(db: Session, username: object) -> int | None:
    name = plain_text(username)
    return db.query(User.id).filter(User.username == name).scalar() if name else None


def _import_blocks(db: Session, user_id: int, social: dict, summary: dict) -> None:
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


def _import_social(db: Session, user_id: int, social: dict, summary: dict) -> None:
    _import_blocks(db, user_id, social, summary)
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
    _mark_job(user_id, finished=True, error=error, summary=summary)


def run(user_id: int, archive_bytes: bytes) -> None:
    db: Session = SessionLocal()
    summary = {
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
    try:
        members = archive_reader.read(archive_bytes, _MEMBERS)
        profile = load_json(members, "profile.json") or {}
        library = load_json(members, "library.json") or []
        comments = load_json(members, "comments.json") or []
        social = load_json(members, "social.json") or {}

        _set(user_id, stage="Restoring profile settings", done=0, total=0)
        user = db.get(User, user_id)
        _apply_profile(user, profile)
        db.commit()

        _import_library(db, user_id, library, summary)
        # Home orders by last_watched_at, which the library rows don't carry
        restamp_last_watched(db, user_id)
        db.commit()
        _import_comments(db, user_id, comments, summary)
        _import_social(db, user_id, social, summary)

        _set(user_id, stage="Done", finished=True, summary=summary, error=None)
        _mark_job(user_id, finished=True, error=None, summary=summary)
        _log.info(
            "Renar-export import finished for user_id=%s: %s library entries, %s episodes, %s comments, %s follows",
            user_id,
            summary["library_entries"],
            summary["episodes"],
            summary["comments"],
            summary["follows"],
        )
    except ImportRefusedError as exc:
        _log.warning("Renar-export import refused for user_id=%s: %s", user_id, exc)
        _finish_failed(user_id, str(exc), summary)
    except Exception:
        db.rollback()
        _log.exception("Renar-export import failed for user_id=%s", user_id)
        _finish_failed(user_id, "Import failed due to an internal error. Please try again or contact support.", summary)
    finally:
        db.close()
