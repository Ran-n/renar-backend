#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/07/07 13:25:15.146587
Revised: 2026/12/09 00:20:14.510851

One upload endpoint, many import origins: POST /import takes whatever file
the user picked, auto-detects which registered importer it belongs to (by
content, not filename — see each importer's own `detect`), and dispatches
to it. GET /import/status reports on whichever importer last ran (or is
still running) for the caller. Adding a new origin — e.g. Letterboxd's own
export, or a future non-file/OAuth-based source — is a matter of adding one
entry to IMPORTERS below; nothing here needs to change per-origin.

Each entry in IMPORTERS is a self-contained importer module (users/
renar_import.py, users/tvtime_import.py, ...) exposing a common shape:
  KIND: str                         stable id ("renar", "tvtime", ...)
  LABEL: str                        display name, for the source picker and
                                     the mismatch error below
  detect(bytes) -> bool             does this file belong to this importer?
  run(user_id, bytes) -> None       blocking; runs the whole import
  progress(user_id) -> dict | None  live in-memory status, or None if idle
  is_running(user_id) -> bool
  start_job(user_id) -> None        records job start (memory + ImportJob)
  abandon_job(user_id, error) -> None  records a claimed job that never ran as failed
  acquire_slot() -> bool            non-blocking; this importer's own
  release_slot() -> None            concurrency budget (independent of the
                                     others' — a slow origin can't starve a
                                     fast one, or vice versa)

GET /import/sources lists (kind, label) for every registered importer, so
the frontend can offer a "which are you importing from?" picker before the
file dialog: the user's pick travels back as `claimed_kind` on the upload,
and is cross-checked against what `detect()` actually finds — agreement
proceeds as normal, disagreement is rejected with a clear "this looks like
X, not Y" instead of either trusting the user's claim blindly or silently
overriding it. Passing no `claimed_kind` (or omitting the picker) still
works exactly as before: detection alone decides.

A connection-based origin with no file at all (an OAuth pull, say) doesn't
fit the "detect from bytes" half of this — it would get its own endpoint
(e.g. "connect account") that calls straight into that importer's run()
after auth, skipping detection. It still shares this same ImportJob table
and status shape, so the frontend's polling/progress code needs no origin-
specific branches either way.
"""

import logging
import threading

import anyio
from fastapi import APIRouter, Depends, Form, HTTPException, UploadFile, status
from sqlalchemy.orm import Session

from ..database import SessionLocal
from ..models import ImportJob, User
from ..schemas import ImportSourceOut, ImportStartedOut, ImportStatusOut
from ..users import renar_import, tvtime_import
from ..users.auth import get_current_user

router = APIRouter(prefix="/import", tags=["import"])
_log = logging.getLogger(__name__)

# Every registered importer, tried in order — first (and only) match wins.
# Order matters only in that a file must never satisfy two detectors at
# once; if that ever becomes possible, put the more specific one first.
IMPORTERS = [renar_import, tvtime_import]

# Bounds how many uploads can be held in memory (up to MAX_UPLOAD_BYTES each)
# at once across ALL origins, during the read-and-detect step only — each
# importer's own acquire_slot()/release_slot() separately bounds how many of
# ITS runs can be in flight for the (much longer) processing step.
MAX_CONCURRENT_UPLOADS = 5
_upload_slots = threading.Semaphore(MAX_CONCURRENT_UPLOADS)

MAX_UPLOAD_BYTES = 200 * 1024 * 1024
# The bytes of every upload are held from the read to the end of its import,
# so the slot caps alone (5 + 3 runs, plus reads) would allow well over a
# gigabyte. One budget for all of them: two of the largest uploads.
MAX_BYTES_IN_FLIGHT = 2 * MAX_UPLOAD_BYTES


class _ByteBudget:
    """Bytes held by uploads and running imports, across every request."""

    def __init__(self, limit: int):
        self._limit = limit
        self._used = 0
        self._lock = threading.Lock()

    def take(self, size: int) -> bool:
        with self._lock:
            if self._used + size > self._limit:
                return False
            self._used += size
            return True

    def give(self, size: int) -> None:
        with self._lock:
            self._used -= size

    @property
    def used(self) -> int:
        with self._lock:
            return self._used


_bytes_in_flight = _ByteBudget(MAX_BYTES_IN_FLIGHT)
_BUSY = "Too many imports running right now. Please try again shortly."
_START_FAILED = "The import could not be started. Please try again shortly."


def _detect(data: bytes):
    for importer in IMPORTERS:
        if importer.detect(data):
            return importer
    return None


async def _read_upload(file: UploadFile, claimed_kind: str | None):
    """The uploaded bytes and the importer they belong to, or the refusal."""
    if (file.size or 0) > MAX_UPLOAD_BYTES:
        raise HTTPException(status_code=status.HTTP_413_CONTENT_TOO_LARGE, detail="File too large")
    data = await file.read()
    # In a thread: parsing an archive's headers is CPU work on untrusted bytes.
    importer = await anyio.to_thread.run_sync(_detect, data)
    if importer is None:
        raise HTTPException(status_code=status.HTTP_422_UNPROCESSABLE_CONTENT, detail="Unrecognized export file")
    if claimed_kind and claimed_kind != importer.KIND:
        claimed_label = next((i.LABEL for i in IMPORTERS if claimed_kind == i.KIND), claimed_kind)
        raise HTTPException(
            status_code=status.HTTP_422_UNPROCESSABLE_CONTENT,
            detail=f"This looks like a {importer.LABEL} export, not {claimed_label}.",
        )
    return data, importer


async def _claim_and_read(file: UploadFile, claimed_kind: str | None, user_id: int):
    """Read the upload under the read slots, then claim its importer's run
    slot and the user's one running job; the importer and the bytes."""
    if not _upload_slots.acquire(blocking=False):
        raise HTTPException(status_code=status.HTTP_429_TOO_MANY_REQUESTS, detail=_BUSY)
    try:
        data, importer = await _read_upload(file, claimed_kind)
    finally:
        _upload_slots.release()
    if not importer.acquire_slot():
        raise HTTPException(status_code=status.HTTP_429_TOO_MANY_REQUESTS, detail=_BUSY)
    # Atomic check-and-set: if a concurrent request for the same user won the
    # race between is_running and here, try_start_job returns False and the
    # slot is released rather than launching a duplicate thread.
    try:
        started = await anyio.to_thread.run_sync(importer.try_start_job, user_id)
    except BaseException:
        importer.release_slot()
        raise
    if not started:
        importer.release_slot()
        raise HTTPException(status_code=status.HTTP_409_CONFLICT, detail="An import is already running")
    return importer, data


@router.get("/sources", response_model=list[ImportSourceOut])
def import_sources():
    return [{"kind": importer.KIND, "label": importer.LABEL} for importer in IMPORTERS]


@router.post("", status_code=status.HTTP_202_ACCEPTED, response_model=ImportStartedOut)
async def import_data(
    file: UploadFile,
    claimed_kind: str | None = Form(None),
    user: User = Depends(get_current_user),
):
    if any(importer.is_running(user.id) for importer in IMPORTERS):
        raise HTTPException(status_code=status.HTTP_409_CONFLICT, detail="An import is already running")
    # The whole body is parsed before this runs, so the size is known; an
    # unknown one counts as the largest allowed.
    held = min(file.size or MAX_UPLOAD_BYTES, MAX_UPLOAD_BYTES)
    if not _bytes_in_flight.take(held):
        raise HTTPException(status_code=status.HTTP_429_TOO_MANY_REQUESTS, detail=_BUSY)
    started = False
    try:
        importer, data = await _claim_and_read(file, claimed_kind, user.id)
        started = True
    finally:
        if not started:
            _bytes_in_flight.give(held)

    _start_worker(importer, user.id, data=data, held=held)
    return {"status": "started", "kind": importer.KIND}


def _start_worker(importer, user_id: int, *, data: bytes, held: int) -> None:
    """Run the import on its own thread. Whatever the claim took is released
    when the run ends; if the thread can't start, nothing else will release it,
    so it is released here and the answer is 503."""

    def _release() -> None:
        importer.finish_user(user_id)
        importer.release_slot()
        _bytes_in_flight.give(held)

    def _run() -> None:
        try:
            importer.run(user_id, data)
        finally:
            _release()

    try:
        threading.Thread(target=_run, daemon=True).start()
    except (RuntimeError, OSError) as exc:
        _log.exception("could not start the import worker for user id=%s", user_id)
        try:
            importer.abandon_job(user_id, _START_FAILED)
        except Exception:
            _log.exception("could not record the failed import start for user id=%s", user_id)
        finally:
            _release()
        raise HTTPException(status_code=status.HTTP_503_SERVICE_UNAVAILABLE, detail=_START_FAILED) from exc


@router.get("/status", response_model=ImportStatusOut)
def import_status(user: User = Depends(get_current_user)):
    for importer in IMPORTERS:
        live = importer.progress(user.id)
        if live is not None:
            return {**live, "kind": importer.KIND}

    # Nothing in memory for this user on any registered importer — either
    # none ever ran on this process, or one did and the process (and its
    # in-memory progress dict) was lost mid-import, e.g. a server restart.
    # ImportJob (written at job start and at completion/failure) tells the
    # two apart: a row stuck at finished=False means the job never got to
    # report back. Picking the most recently updated row across every kind
    # this account has ever run is the right generalization of "my last
    # import" once there can be more than one origin in play.
    db: Session = SessionLocal()
    try:
        job = db.query(ImportJob).filter(ImportJob.user_id == user.id).order_by(ImportJob.updated_at.desc()).first()
    finally:
        db.close()
    if job is None:
        return {
            "stage": "Never run",
            "finished": True,
            "error": None,
            "summary": None,
            "done": 0,
            "total": 0,
            "kind": None,
        }
    if not job.finished:
        return {
            "stage": "Failed",
            "finished": True,
            "error": "Import was interrupted by a server restart. Please re-run it.",
            "summary": None,
            "done": 0,
            "total": 0,
            "kind": job.kind,
        }
    return {
        "stage": "Failed" if job.error else "Done",
        "finished": True,
        "error": job.error,
        "summary": job.summary,
        "done": 0,
        "total": 0,
        "kind": job.kind,
    }
