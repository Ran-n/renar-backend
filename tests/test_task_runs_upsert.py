#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/15 15:42:46.585740
Revised: 2026/12/24 20:21:42.220703

task_runs writes a task's row with one INSERT ... ON CONFLICT, so two first
writes of the same row (an admin toggle and a run's record, or two runs) can't
both insert it and fail on its key, and each write keeps the other's columns.
"""

import threading
from datetime import UTC, datetime

from _waits import PATIENCE_S

from renar_backend import task_runs
from renar_backend.database import SessionLocal
from renar_backend.models import PeriodicTaskRun

_KEY = "episode_check"


def _row() -> PeriodicTaskRun:
    with SessionLocal() as db:
        row = db.get(PeriodicTaskRun, _KEY)
        db.expunge_all()
        return row


def test_a_first_write_makes_the_row_with_its_defaults():
    task_runs.set_interval_minutes(_KEY, 45)
    row = _row()
    assert row.interval_minutes == 45
    assert row.enabled is True


def test_writes_keep_each_others_columns():
    started = datetime(2026, 12, 15, 10, 0, tzinfo=UTC)
    task_runs.record_run(_KEY, started, "ok", detail="3 checked")
    task_runs.disable_task(_KEY)
    task_runs.set_interval_minutes(_KEY, 90)
    task_runs.record_run(_KEY, started, "error", detail="down")
    row = _row()
    assert (row.enabled, row.interval_minutes, row.last_status, row.last_detail) == (False, 90, "error", "down")
    assert row.last_started_at == started


def test_concurrent_first_writes_all_land():
    workers = 6
    barrier = threading.Barrier(workers)
    errors: list[BaseException] = []

    def _write(index: int) -> None:
        barrier.wait()
        try:
            if index % 2:
                task_runs.enable_task(_KEY)
            else:
                task_runs.set_interval_minutes(_KEY, 30)
        except BaseException as exc:  # collected and asserted below
            errors.append(exc)

    threads = [threading.Thread(target=_write, args=(index,)) for index in range(workers)]
    for thread in threads:
        thread.start()
    for thread in threads:
        thread.join(timeout=PATIENCE_S)
    assert errors == []
    row = _row()
    assert (row.enabled, row.interval_minutes) == (True, 30)
