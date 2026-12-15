#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/07/21 00:00:00.000000
Revised: 2026/12/15 07:25:01.701085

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
from sqlalchemy import and_, or_
from sqlalchemy.orm import Session

from ..config import settings
from ..media.storage import image_path
from ..models import ExportJob, User
from . import export_data, export_format, export_library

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
    are the parts renar_import.py reads back; what it leaves out (reviews,
    lists, images, some library fields) is listed in its docstring (TODO 89)."""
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
        archive.writestr(json.dumps(export_format.manifest(), indent=2), export_format.MANIFEST)
        for name, content in files.items():
            archive.writestr(json.dumps(content, indent=2, ensure_ascii=False), name)
        _add_images(archive, export_library.uploaded_images(user, entries))
    return buf.getvalue()


def write_export(user_id: int, content: bytes) -> None:
    path = export_path(user_id)
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(content)


def delete_export(user_id: int) -> None:
    """Remove the user's export archive (a .7z file). An archive that is already gone is fine; any other
    failure is logged as an error and left for the operator, so the caller that
    has already deleted the account or the job carries on."""
    path = export_path(user_id)
    try:
        path.unlink()
    except FileNotFoundError:
        return
    except OSError:
        _log.error("could not delete export file %s; delete it by hand", path, exc_info=True)


def _purge_due(job: ExportJob, user: User) -> bool:
    """Whether a job's row and file go: a ready export at its expiry, a failed job one
    window after it was queued (the same window a ready export is kept for)."""
    if job.error is None:
        return is_export_expired(job.completed_at, export_expiry_days(user))
    return is_export_expired(job.queued_at, export_expiry_days(user))


def _purge_locked(db: Session, user_id: int) -> bool:
    """Delete one account's export and job row if they are still due once the row is locked.

    The purge reads the rows before it deletes, and a re-request can land in between: the
    request commits a reset of the row (not finished, no completed_at) before its build, and
    the build writes the file before it finishes the row again. So the row is locked and read
    again here, and the file is removed only while the row still reads as due. The file is
    per account (export_path), so the one removed is the export of the row read under the lock.
    """
    from . import export_queue  # local import: export_queue already imports from this module

    job = db.query(ExportJob).filter(ExportJob.user_id == user_id).with_for_update().populate_existing().first()
    user = db.query(User).filter(User.id == user_id).populate_existing().first()
    # a re-request's reset row (a build in progress) is not finished, so it is never due
    if job is None or user is None or not job.finished or not _purge_due(job, user):
        db.rollback()  # releases the lock
        return False
    delete_export(user_id)
    export_queue.forget(user_id)  # before the commit, as the file and row go together
    db.delete(job)
    db.commit()
    return True


def purge_expired_exports(db: Session) -> int:
    """Delete the file and ExportJob row for every ready export past its
    account's expiry window (shorter for premium — see
    EXPORT_EXPIRY_DAYS_PREMIUM), and for every failed job one window after it
    was queued, so a forgotten download doesn't sit on disk indefinitely.
    delete_export is also called by accounts.delete_account (after its commit)
    and by export_queue.py, for an archive whose job row is already gone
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
    # The SQL filter only narrows to the widest possible window (premium's
    # shorter one) — an account's actual is_premium (a Python property
    # derived from premium_until, not a plain column) decides the real
    # cutoff per row below, since a query can't push a per-row-varying
    # interval into a single WHERE clause.
    cutoff = datetime.now(UTC) - timedelta(days=EXPORT_EXPIRY_DAYS_PREMIUM)
    # A failed job has no completed_at: its window runs from when it was queued.
    # Its file is removed when it fails (export_queue); this removes the row.
    candidates = (
        db.query(ExportJob, User)
        .join(User, User.id == ExportJob.user_id)
        .filter(
            ExportJob.finished.is_(True),
            or_(
                and_(ExportJob.error.isnot(None), ExportJob.queued_at < cutoff),
                ExportJob.completed_at < cutoff,
            ),
        )
        .all()
    )
    due = [job.user_id for job, user in candidates if _purge_due(job, user)]
    purged = 0
    for user_id in due:
        if _purge_locked(db, user_id):
            purged += 1
    return purged
