#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/29 19:00:00.000000
Revised: 2026/12/01 10:28:42.694333

The durable ImportJob row of an importer run. The importers keep their live
progress in memory (import_progress.py); this row is what GET /import/status
falls back to after a restart, so it is written at job start and at
completion or failure only.
"""

import logging

from ..database import SessionLocal
from ..models import ImportJob

_log = logging.getLogger(__name__)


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
    except Exception:
        db.rollback()
        _log.warning("Failed to persist %s import job state for user_id=%s", kind, user_id, exc_info=True)
    finally:
        db.close()
