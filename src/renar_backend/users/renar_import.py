#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/07/27 00:00:00.000000
Revised: 2026/12/23 21:17:49.809839

Import a Renar-native export (users/export.py's .7z of profile/library/
comments/social JSON) back into an account: the write side of GDPR Art.
20's data portability. One of several importers registered in
routers/imports.py's dispatch table (see that module's docstring).

What comes back: the profile settings (those the profile and style endpoints
accept now; a premium choice from a lapsed subscription is skipped); the
library, each entry with its status, rating, notes, link, favourite flag, the
date it was added, status history, episode watches, rewatches (watch events) and
season grades, and for a book its authors, pages, own page count and edition
(users/renar_import_books.py); the lists (users/renar_import_lists.py); the
reviews, for an account that may write them (users/renar_import_reviews.py); the
comments with their reply threads (users/renar_import_comments.py); the following
list and the block list with its dates (users/renar_import_social.py); and the
pictures: avatar, background, custom posters, backdrops and episode stills, the
premium ones only while subscribed (users/renar_import_pictures.py).

What does not: the export's activity file (reactions, reports, notifications,
sign-ins and request counts) and the followers, which describe other people's
actions or the server's own records; the account's name, e-mail, premium and
verification, which are the new account's own; the badges and the daily streak
(badges.json), since anyone could write themselves one; and comments replying to someone
else's.

Catalog titles are shared. A film's or series' Title has its details asked of
TMDB, once per title per run, and a book's of Open Library (its work, authors
and pages); while either is down, the file's own names stand, as for a title
added by hand. Every row carries its own TMDB id, so there is no fuzzy matching
and no worker pool: rows run one after another on one thread.

Merge semantics mirror the TV Time importer throughout: an existing row
never gets clobbered, only filled in where it was empty or extended with
new episode/comment/follow data — so re-running an import (or importing
into an account that already has data) is always safe. One status is
corrected rather than kept: a completed show that is still airing becomes
watching, as the app itself settles it (catalog/progress.py); the rule
applies to every entry an import touches (renar_import_library.py).

Comment reply threads: this account's own export only contains its own
comments (see export.py), so a reply's parent is only reconstructible when
that parent is ALSO one of this user's own comments present in the same
export (a self-reply chain). A reply to someone else's comment is dropped
rather than guessed at — attaching it to an unrelated row by unverifiable
id coincidence would misrepresent it, and cross-instance ids aren't
comparable at all. Same documented limitation as the TV Time importer.

Blocks go first, so a follow across a block (restored or already standing)
is skipped instead of undoing it. The export's followers are not restored:
they record other accounts' choice to follow this one.
"""

import logging
import threading
from collections import Counter
from dataclasses import dataclass

from pydantic import ValidationError
from sqlalchemy.orm import Session

from ..catalog.watch_next import restamp_last_watched
from ..database import SessionLocal
from ..models import User
from ..schemas import PremiumStyleUpdate, ProfileUpdate
from . import archive_reader, import_jobs, import_progress, renar_import_refs
from .export_format import MANIFEST
from .import_limits import MAX_IMPORT_REWATCHES, ImportRefusedError, ImportTooLargeError, load_json, log_dropped
from .import_readers import json_objects
from .premium import premium_active, profile_choice_allowed
from .renar_import_comments import import_comments
from .renar_import_library import import_library
from .renar_import_lists import import_lists
from .renar_import_pictures import PictureSlot, import_pictures, profile_pictures
from .renar_import_reviews import import_reviews
from .renar_import_run import ImportRun
from .renar_import_social import import_social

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
    plausibly produce a file matching this. A file that holds it but is too
    large or damaged raises its refusal (ImportRefusedError) rather than
    reading as some other kind of file."""
    return archive_reader.holds(data, "profile.json")


def refusal(data: bytes) -> str | None:
    """Why an upload this importer recognises is still not read (its manifest
    names no current format), or None. routers/imports.py answers 422 with it."""
    try:
        renar_import_refs.check_manifest(archive_reader.read(data, (MANIFEST,)))
    except ImportTooLargeError:
        raise  # answered 413 by the router, not as a refusal text
    except ImportRefusedError as exc:
        return str(exc)
    return None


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
    import_progress.start(
        _progress, user_id, stage="Starting", done=0, total=0, finished=False, error=None, summary=None
    )
    _mark_job_started(user_id)


def _set(user_id: int, **kw) -> None:
    import_progress.update(_progress, user_id, **kw)


def _mark_job_started(user_id: int) -> None:
    import_jobs.write_job(KIND, user_id, finished=False, error=None, summary=None)


def _mark_job_finished(user_id: int, error: str | None, summary: dict | None) -> None:
    import_jobs.write_job(KIND, user_id, finished=True, error=error, summary=summary)


# The JSON files read; of the rest, only the pictures these name are (renar_import_pictures.py).
_MEMBERS = (
    MANIFEST,
    "profile.json",
    "library.json",
    "lists.json",
    "reviews.json",
    "comments.json",
    "social.json",
)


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


def _allowed_now(user: User, field: str, value: object) -> bool:
    """Whether the account may hold ``value`` today: a premium choice from an
    export made while subscribed is skipped once the subscription has lapsed,
    as PATCH /auth/profile and /premium/style would refuse it."""
    if field in PremiumStyleUpdate.model_fields and not premium_active(user, "style"):
        return False
    return profile_choice_allowed(user, field, value)


def _apply_profile(user: User, profile: dict) -> None:
    for field in _PROFILE_FIELDS:
        value = _valid_setting(field, profile.get(field))
        if value is None:
            continue
        if _allowed_now(user, field, value):
            setattr(user, field, value)
        else:
            _log.info("import: profile setting %s skipped, it needs premium", field)


def _finish_failed(user_id: int, error: str, summary: dict) -> None:
    # done/total too: a run refused before its first stage (an old or unreadable archive) still answers the status poll
    _set(user_id, stage="Failed", finished=True, error=error, summary=summary, done=0, total=0)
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
        "lists": 0,
        "list_items": 0,
        "lists_skipped": 0,
        "list_items_skipped": 0,
        "reviews": 0,
        "reviews_skipped": 0,
        "comments": 0,
        "comments_skipped": 0,
        "follows": 0,
        "follows_skipped": 0,
        "blocks": 0,
        "pictures": 0,
        "pictures_skipped": 0,
    }


def _member(members: dict[str, bytes], name: str, want: type, *, dropped: Counter[str]):
    """The named member's JSON when it is a `want` (a list or an object); a
    member of another type is counted in `dropped` and read as empty, and a
    member the archive lacks is empty without a count."""
    if name not in members:
        return want()
    value = load_json(members, name)
    if isinstance(value, want):
        return value
    _log.info("%s holds a JSON %s, not a %s: left out", name, type(value).__name__, want.__name__)
    dropped[f"{name} of the wrong type"] += 1
    return want()


@dataclass(frozen=True)
class _Parts:
    """The archive's JSON files, each of the shape its reader walks."""

    profile: dict
    library: list[dict]
    lists: list[dict]
    reviews: list[dict]
    comments: list[dict]
    social: dict


def _read_parts(user_id: int, archive_bytes: bytes) -> _Parts:
    members = archive_reader.read(archive_bytes, _MEMBERS)
    renar_import_refs.check_manifest(members)
    # A hand-edited file may hold any JSON: a member of the wrong shape reads as empty, and is counted.
    dropped: Counter[str] = Counter()

    def rows(name: str) -> list[dict]:
        return json_objects(_member(members, name, list, dropped=dropped))

    parts = _Parts(
        profile=_member(members, "profile.json", dict, dropped=dropped),
        library=rows("library.json"),
        lists=rows("lists.json"),
        reviews=rows("reviews.json"),
        comments=rows("comments.json"),
        social=_member(members, "social.json", dict, dropped=dropped),
    )
    log_dropped(user_id, "export", dropped)
    return parts


def _import_parts(db: Session, run: ImportRun, parts: _Parts) -> list[PictureSlot]:
    """Restore everything but the pictures, and answer those the files name."""
    run.report(stage="Restoring profile settings", done=0, total=0)
    user = db.get(User, run.user_id)
    if user is None:
        raise ImportRefusedError("This account no longer exists.")
    _apply_profile(user, parts.profile)
    db.commit()
    pictures = profile_pictures(parts.profile) + import_library(db, parts.library, run=run)
    # Home orders by last_watched_at, which the library rows don't carry
    restamp_last_watched(db, run.user_id)
    db.commit()
    import_lists(db, parts.lists, run)
    import_reviews(db, parts.reviews, run)
    import_comments(db, parts.comments, run)
    import_social(db, run, parts.social)
    return pictures


def _import_archive(db: Session, user_id: int, archive_bytes: bytes, *, summary: dict) -> None:
    import_run = ImportRun(
        user_id=user_id,
        summary=summary,
        report=lambda **fields: _set(user_id, **fields),
        rewatches_left=MAX_IMPORT_REWATCHES,
    )
    # the files' JSON is let go before the pictures, the largest part, are read
    pictures = _import_parts(db, import_run, _read_parts(user_id, archive_bytes))
    import_pictures(db, import_run, pictures, archive=archive_bytes)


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
    except Exception as exc:
        db.rollback()
        import_jobs.log_run_failure(_log, "Renar-export import", user_id, error=exc)
        _finish_failed(user_id, "Import failed due to an internal error. Please try again or contact support.", summary)
    finally:
        db.close()
