#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/07/21 00:00:00.000000
Revised: 2026/12/15 13:36:12.687991

Priority queue for building personal-data exports (see users/export.py).

Building an export is cheap today (a handful of DB reads plus a small 7z
archive of JSON files), so a single worker thread processing one job at a time is plenty —
the queue isn't about throughput, it's about ordering: premium requests are
dequeued ahead of free ones because premium pays for compute priority, same
as any other resource-priority perk. It is NOT a way to slow down or
discourage the free path — data portability is a GDPR right (Art. 20) and
must stay free and available to every account regardless of subscription;
see the "Your rights" section of docs/privacy-policy.md. Ties (both
premium, or both free) resolve FIFO by request order.
"""

import heapq
import itertools
import logging
import threading

from ..database import SessionLocal
from ..models import ExportJob, User, utcnow
from .export import build_export, delete_export, write_export
from .import_jobs import log_failure

_log = logging.getLogger(__name__)

_lock = threading.Lock()
_not_empty = threading.Condition(_lock)
_heap: list[tuple[int, int, int]] = []  # (priority, seq, user_id) — see PRIORITY_*
_counter = itertools.count()
_queued_user_ids: set[int] = set()
_worker_started = False
# Whether the worker is building one now; changed under _lock, waited on by drain().
_building = False

# Live progress, mirrored to the durable ExportJob row at start/finish. A
# server restart wipes this dict; ExportJob.finished lets a status poll
# after that tell "was queued, got dropped by the restart" apart from
# "never requested" — same pattern as routers/imports.py's ImportJob.
_progress: dict[int, dict] = {}


def status(user_id: int) -> dict | None:
    return _progress.get(user_id)


def forget(user_id: int) -> None:
    """Drop any cached progress for `user_id` — used by
    users/export.py::purge_expired_exports so a stale in-memory "ready"
    entry doesn't keep answering ready after the underlying file and DB row
    are gone (see routers/export.py's export_status, which checks this
    cache first)."""
    _progress.pop(user_id, None)


PRIORITY_PREMIUM = 0
PRIORITY_FREE = 1


def priority_for(user: User) -> int:
    """Premium exports are dequeued first; see the module docstring."""
    return PRIORITY_PREMIUM if user.is_premium else PRIORITY_FREE


def enqueue(user_id: int, priority: int) -> None:
    """Queue (or re-queue) this user's export. A repeat request while one is
    already queued just leaves it queued once — no point building the same
    export twice back to back."""
    with _not_empty:
        _progress[user_id] = {"state": "queued"}
        if user_id not in _queued_user_ids:
            _queued_user_ids.add(user_id)
            heapq.heappush(_heap, (priority, next(_counter), user_id))
            _not_empty.notify()
    _ensure_worker()


def _ensure_worker() -> None:
    global _worker_started
    with _lock:
        if _worker_started:
            return
        _worker_started = True
    threading.Thread(target=_worker_loop, daemon=True, name="export-worker").start()


def _worker_loop() -> None:
    while True:
        with _not_empty:
            while not _heap:
                _not_empty.wait()
            _, _, user_id = heapq.heappop(_heap)
            _queued_user_ids.discard(user_id)
            _set_building(True)
        try:
            _run(user_id)
        finally:
            with _not_empty:
                _set_building(False)


def _set_building(building: bool) -> None:
    """Call under ``_lock``; wakes drain() when the worker goes idle."""
    global _building
    _building = building
    _not_empty.notify_all()


def drain(timeout: float) -> bool:
    """Drop the exports still queued and wait for the one being built to end
    (the test suite calls it before it drops the tables a build reads). True
    when the worker is idle, False when ``timeout`` seconds weren't enough."""
    with _not_empty:
        _heap.clear()
        _queued_user_ids.clear()
        return _not_empty.wait_for(lambda: not _building, timeout=timeout)


# The real exception goes to the log only: callers see this, via
# GET /export/data/status.
_GENERIC_ERROR = "Export failed due to an internal error. Please try again or contact support."


def _run(user_id: int) -> None:
    """Build one export. Never raises: the worker thread runs every later
    export too, so one failure (an unreachable database included) must not
    end it."""
    _progress[user_id] = {"state": "processing"}
    built, failure = False, None
    try:
        built = _build(user_id)
    except Exception as exc:
        failure = exc
    if failure is not None:
        # Recorded after the handler, not inside it: a failure to record would
        # otherwise carry this one, DETAIL included, as its chained context.
        log_failure(_log, failure, "export failed for user_id=%s", user_id)
        _record_failure(user_id)
        _progress[user_id] = {"state": "failed", "error": _GENERIC_ERROR}
        return
    if built:
        _progress[user_id] = {"state": "ready"}
    else:
        _progress.pop(user_id, None)


def _build(user_id: int) -> bool:
    """Write the archive and mark the job done; False if the account was
    deleted while queued or while this ran."""
    with SessionLocal() as db:
        user = db.get(User, user_id)
        if user is None:
            return False
        write_export(user_id, build_export(user, db))
        job = db.get(ExportJob, user_id)
        if job is None:
            # Purged meanwhile, after delete_account removed the file: with
            # no row left, nothing else would ever remove this one.
            delete_export(user_id)
            return False
        job.finished = True
        job.error = None
        job.completed_at = utcnow()
        db.commit()
        return True


def _record_failure(user_id: int) -> None:
    """Mark the job failed and remove the file: a build that wrote its archive
    and then failed to commit, or a re-request that failed after an expired
    export, may both have left one. A failed job never serves a file."""
    delete_export(user_id)
    try:
        with SessionLocal() as db:
            job = db.get(ExportJob, user_id)
            if job is None:
                return
            job.finished = True
            job.error = _GENERIC_ERROR
            db.commit()
    except Exception as exc:
        log_failure(_log, exc, "could not record the failed export of user_id=%s", user_id, level=logging.ERROR)
