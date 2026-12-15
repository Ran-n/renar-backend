#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/29 19:00:00.000000
Revised: 2026/12/14 19:05:57.333528

The durable ImportJob row of an importer run. The importers keep their live
progress in memory (import_progress.py); this row is what GET /import/status
falls back to after a restart, so it is written at job start and at
completion or failure only.
"""

import logging

from sqlalchemy.exc import DBAPIError

from ..database import SessionLocal, error_summary
from ..models import ImportJob

_log = logging.getLogger(__name__)


def log_failure(log: logging.Logger, error: Exception, message: str, *args, level: int = logging.WARNING) -> None:
    """Logs `message` (with `args`) and the failure it met. A database error is
    logged as its summary alone: its traceback carries the database's DETAIL
    line, which quotes the row's values. Any other failure keeps its traceback."""
    if isinstance(error, DBAPIError):
        log.log(level, message + ": %s", *args, error_summary(error))
    else:
        log.log(level, message, *args, exc_info=error)


def log_run_failure(log: logging.Logger, label: str, user_id: int, *, error: Exception) -> None:
    """The log line of a run that failed (see log_failure)."""
    log_failure(log, error, "%s failed for user_id=%s", label, user_id, level=logging.ERROR)


def write_job(kind: str, user_id: int, **state) -> None:
    """Upsert the ImportJob row of (`user_id`, `kind`) with the given fields.

    A failure is logged and swallowed: the run itself must not die because its
    status row could not be written.
    """
    db = SessionLocal()
    try:
        job = db.get(ImportJob, (user_id, kind))
        if job is None:
            job = ImportJob(user_id=user_id, kind=kind)
            db.add(job)
        for field, value in state.items():
            setattr(job, field, value)
        db.commit()
    except Exception as exc:
        db.rollback()
        log_failure(_log, exc, "Failed to persist %s import job state for user_id=%s", kind, user_id)
    finally:
        db.close()
