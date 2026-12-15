#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/15 02:40:49.526352
Revised: 2026/12/15 02:44:48.619243

Regression test for the export purge racing a re-request: an expired export
read by the purge, then re-requested and rebuilt before the purge deletes, must
keep its fresh file and its job row (users/export.py purge_expired_exports).
"""

from datetime import timedelta

import pytest

from renar_backend.database import SessionLocal
from renar_backend.models import ExportJob, utcnow
from renar_backend.users import export as export_mod

pytestmark = pytest.mark.regression


@pytest.fixture
def exports_dir(tmp_path, monkeypatch):
    monkeypatch.setattr(export_mod, "EXPORTS_ROOT", tmp_path)
    return tmp_path


def _re_request_and_rebuild(user_id: int) -> None:
    """What the request handler and the worker do to a finished job: reset it, then finish it with a new file."""
    db = SessionLocal()
    try:
        job = db.get(ExportJob, user_id)
        job.finished = False
        job.completed_at = None
        job.queued_at = utcnow()
        db.commit()
        export_mod.write_export(user_id, b"fresh")
        job.finished = True
        job.completed_at = utcnow()
        db.commit()
    finally:
        db.close()


def _seed_expired_export(user_id: int) -> None:
    """A finished export past the free window, with its file on disk."""
    expired = utcnow() - timedelta(days=export_mod.EXPORT_EXPIRY_DAYS_FREE + 1)
    with SessionLocal() as db:
        db.add(ExportJob(user_id=user_id, queued_at=expired, finished=True, completed_at=expired))
        db.commit()
    export_mod.write_export(user_id, b"old")


def _reset_only(user_id: int) -> None:
    """The request handler's reset alone: the build it queued has not finished."""
    with SessionLocal() as db:
        job = db.get(ExportJob, user_id)
        job.finished = False
        job.completed_at = None
        job.queued_at = utcnow()
        db.commit()


def _step_after_the_read(monkeypatch, user_id: int, step) -> list[bool]:
    """Run `step` for the account once, after the purge has read its expired row and before it decides."""
    real_due = export_mod._purge_due
    ran: list[bool] = []

    def step_once_then_decide(job, account):
        if not ran:
            ran.append(True)
            step(user_id)
        return real_due(job, account)  # decided on the row as the purge read it

    monkeypatch.setattr(export_mod, "_purge_due", step_once_then_decide)
    return ran


def test_an_export_re_requested_after_the_purge_read_it_is_kept(alice, exports_dir, monkeypatch):
    user_id = alice[0]["id"]
    _seed_expired_export(user_id)
    ran = _step_after_the_read(monkeypatch, user_id, _re_request_and_rebuild)
    with SessionLocal() as db:
        purged = export_mod.purge_expired_exports(db)

    assert ran == [True]
    assert purged == 0
    assert export_mod.export_path(user_id).read_bytes() == b"fresh"
    with SessionLocal() as db:
        job = db.get(ExportJob, user_id)
        assert job is not None and job.finished and job.completed_at is not None


def test_an_export_whose_rebuild_is_under_way_is_not_purged(alice, exports_dir, monkeypatch):
    user_id = alice[0]["id"]
    _seed_expired_export(user_id)
    ran = _step_after_the_read(monkeypatch, user_id, _reset_only)
    with SessionLocal() as db:
        purged = export_mod.purge_expired_exports(db)

    assert ran == [True]
    assert purged == 0
    assert export_mod.export_path(user_id).read_bytes() == b"old"
    with SessionLocal() as db:
        job = db.get(ExportJob, user_id)
        assert job is not None and not job.finished
