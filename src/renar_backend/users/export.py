#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/07/21 00:00:00.000000
Revised: 2026/12/01 10:28:29.571133

Builds a user's personal-data export (GDPR Art. 20 — the right to data
portability): everything the account's owner gave Renar or made by using it
(see export_data.py and export_library.py), as one JSON file per data category inside a 7z archive
for download, plus the images they uploaded — mirrors how Google Takeout and
similar exports split by category rather than shipping one giant blob. Runs
on export_queue's worker rather than inline in a request (see that module's
docstring for why a queue exists at all).
"""

import io
import json
import logging
from datetime import UTC, datetime, timedelta
from pathlib import Path

import py7zr
from sqlalchemy.orm import Session

from ..config import settings
from ..media.storage import image_path
from ..models import ExportJob, User
from . import export_data, export_library

_log = logging.getLogger(__name__)

EXPORTS_ROOT = Path(settings.media_dir) / "exports"

# A ready export both blocks a fresh request (cooldown) and stops being
# offered for download (expiry) after the same window — with a matching
# cooldown and expiry, the moment re-requesting is allowed again is exactly
# the moment the old one disappears, so there's no in-between state where a
# stale-but-still-ready export and a fresh request could coexist. Premium
# gets a shorter window (once a day) as a compute-priority perk, same
# reasoning as export_queue's dequeue-order priority — the GDPR right
# itself (that an export exists at all, ever) stays identical for everyone;
# only how often a *fresh* one can be rebuilt differs.
EXPORT_EXPIRY_DAYS_FREE = 7
EXPORT_EXPIRY_DAYS_PREMIUM = 1


def export_path(user_id: int) -> Path:
    return EXPORTS_ROOT / f"{user_id}.7z"


def export_expiry_days(user: User) -> int:
    """How long this account's ready export stays downloadable."""
    return EXPORT_EXPIRY_DAYS_PREMIUM if user.is_premium else EXPORT_EXPIRY_DAYS_FREE


def is_export_expired(completed_at: datetime | None, expiry_days: int = EXPORT_EXPIRY_DAYS_FREE) -> bool:
    """True once `completed_at` is missing or older than this account's
    tier-specific expiry window. Missing (None) covers a job that's
    queued/processing/failed — never "ready", so always treated as
    expired/absent rather than eternally valid."""
    if completed_at is None:
        return True
    return datetime.now(UTC) - completed_at >= timedelta(days=expiry_days)


def export_is_ready(job: ExportJob | None, user: User) -> bool:
    """The single source of truth for "ready" that routers/export.py's
    status, download, and cooldown checks all share — a DB row saying
    finished/unexpired is not enough on its own: the row can outlive its
    file (deleted out of band, or written by an older build under a
    different name/format — this is a real bug that shipped once already,
    where export_status trusted the row alone and reported "ready" for a
    row whose file was a leftover `.zip` from before the format became
    `.7z`, while download_export's separate is_file() check correctly
    404'd the same request). Checking the file here too means both
    endpoints can never disagree again.
    """
    if job is None or not job.finished or job.error:
        return False
    if is_export_expired(job.completed_at, export_expiry_days(user)):
        return False
    return export_path(job.user_id).is_file()


def _add_images(archive: py7zr.SevenZipFile, hashes: set[str]) -> None:
    for hash_ in sorted(hashes):
        path = image_path(hash_)
        if path.is_file():
            archive.write(path, f"images/{hash_}.jpg")
        else:
            _log.error("export: image %s has no file in the store", hash_)


def build_export(user: User, db: Session) -> bytes:
    """The account's archive. Only ever reads `user`'s own rows — nothing
    here can leak another account's data. profile/library/comments/social
    are what renar_import.py restores from."""
    entries = export_library.library_entries(user, db)
    files = {
        "profile.json": export_data.profile(user),
        "library.json": export_library.library(entries),
        "comments.json": export_data.comments(user, db),
        "social.json": export_data.social(user, db),
        "lists.json": export_data.lists(user, db),
        "reviews.json": export_data.reviews(user, db),
        "activity.json": export_data.activity(user, db),
    }
    buf = io.BytesIO()
    with py7zr.SevenZipFile(buf, "w") as archive:
        for name, content in files.items():
            archive.writestr(json.dumps(content, indent=2, ensure_ascii=False), name)
        _add_images(archive, export_library.uploaded_images(user, entries))
    return buf.getvalue()


def write_export(user_id: int, content: bytes) -> None:
    path = export_path(user_id)
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(content)


def delete_export(user_id: int) -> None:
    """Remove the user's export zip. A zip that is already gone is fine; any other
    failure is logged as an error and left for the operator, so the caller that
    has already deleted the account or the job carries on."""
    path = export_path(user_id)
    try:
        path.unlink()
    except FileNotFoundError:
        return
    except OSError:
        _log.error("could not delete export file %s; delete it by hand", path, exc_info=True)


def purge_expired_exports(db: Session) -> int:
    """Delete the file and ExportJob row for every ready export past its
    account's expiry window (shorter for premium — see
    EXPORT_EXPIRY_DAYS_PREMIUM), so a forgotten download doesn't sit on disk
    indefinitely. delete_export is also called by accounts.delete_account (after
    its commit) and by export_queue.py, for a zip whose job row is already gone
    (the build finished after a purge, or the build failed after its row was
    removed).
    Returns the number of exports purged. Periodic-task entry point is
    social/notifier.py's export cleanup loop; see task_runs.py for the
    admin-configurable schedule/toggle.

    Also drops each user's export_queue in-memory cache entry: that cache
    never naturally clears within a running process (see
    routers/export.py's export_status, which checks it first), so leaving
    a stale "ready" entry there would keep answering ready even after the
    file and row are both gone.
    """
    from . import export_queue  # local import: export_queue already imports from this module

    # The SQL filter only narrows to the widest possible window (premium's
    # shorter one) — an account's actual is_premium (a Python property
    # derived from premium_until, not a plain column) decides the real
    # cutoff per row below, since a query can't push a per-row-varying
    # interval into a single WHERE clause.
    cutoff = datetime.now(UTC) - timedelta(days=EXPORT_EXPIRY_DAYS_PREMIUM)
    candidates = (
        db.query(ExportJob, User)
        .join(User, User.id == ExportJob.user_id)
        .filter(ExportJob.finished.is_(True), ExportJob.error.is_(None), ExportJob.completed_at < cutoff)
        .all()
    )
    purged = 0
    for job, user in candidates:
        if not is_export_expired(job.completed_at, export_expiry_days(user)):
            continue
        delete_export(job.user_id)
        export_queue.forget(job.user_id)
        db.delete(job)
        purged += 1
    db.commit()
    return purged
