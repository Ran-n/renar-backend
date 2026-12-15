#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/08/27 11:17:50.226741
Revised: 2026/12/10 19:52:09.264408

Covers social/notifier.py's eight periodic-task loops (`_episode_check_loop`,
`_episode_history_sync_loop`, ...) — previously untested, per TODO.md's
Testing entry ("mostly the periodic-task loop bodies rather than the testable
`*_once()` functions the suite already exercises"). All eight share one shape
(sleep, check task_runs.is_enabled, run the `*_once` function via
asyncio.to_thread, record success/failure via task_runs.record_run, sleep
again) so one parametrized harness drives all of them: run one real
iteration, then break out via a CancelledError raised from the loop's own
second `asyncio.sleep` call rather than a hard timeout, and assert the
skip/success/failure branches all behave and — most importantly — that an
exception from the `*_once()` function never escapes the loop (a periodic
task that dies once must not stop running forever).
"""

import asyncio
import threading
from contextlib import suppress

import pytest
from _catalog_helpers import catalog_title_id

from renar_backend import task_runs
from renar_backend.social import notifier

_LOOPS = [
    (notifier._episode_check_loop, "episode_check", "check_once"),
    (notifier._episode_history_sync_loop, "episode_history_sync", "sync_episode_history_once"),
    (notifier._film_check_loop, "film_check", "check_films_once"),
    (notifier._tmdb_metadata_resync_loop, "tmdb_metadata_resync", "resync_tmdb_metadata_once"),
    (notifier._unmatched_title_retry_loop, "unmatched_title_retry", "retry_unmatched_titles_once"),
    (notifier._email_confirmation_cleanup_loop, "email_confirmation_cleanup", "cleanup_unconfirmed_accounts_once"),
    (notifier._export_cleanup_loop, "export_cleanup", "purge_expired_exports_once"),
    (notifier._account_purge_loop, "account_purge", "purge_expired_deletions_once"),
]


class _StopAfterOneIteration(Exception):
    pass


def _run_one_iteration(monkeypatch, loop_fn):
    """Drives `loop_fn()` through its initial sleep + exactly one loop body,
    then breaks out via the loop's own second `asyncio.sleep(...)` call
    (the per-task reschedule sleep) instead of a hard timeout — a real
    `while True` never returns on its own."""
    sleeps = []

    async def fake_sleep(seconds):
        sleeps.append(seconds)
        if len(sleeps) >= 2:
            raise _StopAfterOneIteration
        return None

    monkeypatch.setattr(notifier.asyncio, "sleep", fake_sleep)
    with pytest.raises(_StopAfterOneIteration):
        asyncio.run(loop_fn())
    return sleeps


@pytest.mark.parametrize("loop_fn,task_key,once_name", _LOOPS)
def test_loop_runs_once_and_records_success(monkeypatch, loop_fn, task_key, once_name):
    monkeypatch.setattr(task_runs, "is_enabled", lambda key: True)
    monkeypatch.setattr(task_runs, "get_interval_minutes", lambda key: 5)
    recorded = []
    monkeypatch.setattr(task_runs, "record_run", lambda key, started, status, detail: recorded.append((key, status)))
    monkeypatch.setattr(notifier, once_name, lambda: 3)

    _run_one_iteration(monkeypatch, loop_fn)

    assert recorded == [(task_key, "ok")]


@pytest.mark.parametrize("loop_fn,task_key,once_name", _LOOPS)
def test_loop_records_failure_and_does_not_crash(monkeypatch, loop_fn, task_key, once_name):
    """The `*_once()` call raising must not escape the loop — a periodic
    task that dies on one bad run would otherwise never run again."""
    monkeypatch.setattr(task_runs, "is_enabled", lambda key: True)
    monkeypatch.setattr(task_runs, "get_interval_minutes", lambda key: 5)
    recorded = []
    monkeypatch.setattr(task_runs, "record_run", lambda key, started, status, detail: recorded.append((key, status)))

    def boom():
        raise RuntimeError("transient failure")

    monkeypatch.setattr(notifier, once_name, boom)

    _run_one_iteration(monkeypatch, loop_fn)

    assert recorded == [(task_key, "error")]


@pytest.mark.parametrize("loop_fn,task_key,once_name", _LOOPS)
def test_loop_skips_once_call_when_disabled(monkeypatch, loop_fn, task_key, once_name):
    monkeypatch.setattr(task_runs, "is_enabled", lambda key: False)
    monkeypatch.setattr(task_runs, "get_interval_minutes", lambda key: 5)
    calls = []
    monkeypatch.setattr(notifier, once_name, lambda: calls.append(1) or 0)
    recorded = []
    monkeypatch.setattr(task_runs, "record_run", lambda key, started, status, detail: recorded.append((key, status)))

    _run_one_iteration(monkeypatch, loop_fn)

    assert calls == []
    assert recorded == []


@pytest.mark.parametrize("loop_fn,task_key,once_name", _LOOPS)
def test_loop_keeps_task_state_reads_off_the_event_loop(monkeypatch, loop_fn, task_key, once_name):
    """task_runs reads the database whenever its cache is stale, so each of
    its calls must run in a worker thread, never on the loop's own thread."""
    loop_thread = threading.current_thread()
    off_loop = []

    def _probe(value):
        def probe(*_args, **_kwargs):
            off_loop.append(threading.current_thread() is not loop_thread)
            return value

        return probe

    monkeypatch.setattr(task_runs, "is_enabled", _probe(True))
    monkeypatch.setattr(task_runs, "get_interval_minutes", _probe(5))
    monkeypatch.setattr(task_runs, "record_run", _probe(None))
    monkeypatch.setattr(notifier, once_name, _probe(0))

    _run_one_iteration(monkeypatch, loop_fn)

    assert len(off_loop) >= 4  # is_enabled, the job, record_run, get_interval_minutes
    assert all(off_loop)


def test_start_periodic_tasks_launches_every_loop(monkeypatch):
    async def _drive():
        tasks = notifier.start_periodic_tasks()
        try:
            assert len(tasks) == len(task_runs.TASKS) - 1  # strike_cleanup runs in AbuseGuardMiddleware
            assert all(isinstance(t, asyncio.Task) for t in tasks)
        finally:
            for t in tasks:
                t.cancel()
            for t in tasks:
                with suppress(asyncio.CancelledError):
                    await t

    asyncio.run(_drive())


# ---------------------------------------------------------------------------
# fetch_show / fetch_film module-level helpers
# ---------------------------------------------------------------------------


def test_fetch_show_delegates_to_tmdb_get(monkeypatch):
    asked = []
    monkeypatch.setattr(
        notifier, "tmdb_get", lambda path, params=None: asked.append((path, params)) or {"id": 1, "name": "Dark"}
    )
    assert notifier.fetch_show(70523) == {"id": 1, "name": "Dark"}
    assert asked == [("/tv/70523", {"append_to_response": "external_ids,credits"})]  # one request, with credits


def test_fetch_film_delegates_to_tmdb_get(monkeypatch):
    asked = []
    monkeypatch.setattr(
        notifier, "tmdb_get", lambda path, params=None: asked.append((path, params)) or {"id": 2, "title": "Dune"}
    )
    assert notifier.fetch_film(438631) == {"id": 2, "title": "Dune"}
    assert asked == [("/movie/438631", {"append_to_response": "external_ids,credits"})]


# ---------------------------------------------------------------------------
# *_once() wrapper functions — each opens a real SessionLocal and delegates
# ---------------------------------------------------------------------------


def test_check_once_with_empty_db():
    """check_once() must open a session, run check_new_episodes, and return 0
    for an empty library."""
    assert notifier.check_once() == 0


def test_check_films_once_with_empty_db():
    assert notifier.check_films_once() == 0


def test_sync_episode_history_once_with_empty_db():
    assert notifier.sync_episode_history_once() == 0


def test_resync_tmdb_metadata_once_with_empty_db():
    assert notifier.resync_tmdb_metadata_once() == 0


def test_retry_unmatched_titles_once_with_empty_db():
    """With no unmatched titles, retry_unmatched_titles_once returns 0.
    Also exercises the lazy import of tvtime_import search helpers
    (lines 292–299) that only runs when no stubs are provided."""
    assert notifier.retry_unmatched_titles_once() == 0


def test_cleanup_unconfirmed_accounts_once_with_empty_db():
    assert notifier.cleanup_unconfirmed_accounts_once() == 0


def test_purge_expired_exports_once_with_empty_db():
    assert notifier.purge_expired_exports_once() == 0


# ---------------------------------------------------------------------------
# sync_episode_history: happy-path and exception-path
# ---------------------------------------------------------------------------


def test_sync_episode_history_calls_sync_show_episodes_per_tracked_show(client, alice, monkeypatch):
    _, headers = alice
    client.post(
        "/media",
        json={"media_type": "tv_show", "title_id": catalog_title_id("tv_show", 70523, "Dark"), "status": "watching"},
        headers=headers,
    )

    from renar_backend.database import SessionLocal

    calls = []
    monkeypatch.setattr(notifier, "sync_show_episodes", lambda db, title: calls.append(title.id))

    db = SessionLocal()
    try:
        n = notifier.sync_episode_history(db)
    finally:
        db.close()

    assert n == 1
    assert len(calls) == 1


def test_sync_episode_history_catches_exception_and_returns_count(client, alice, monkeypatch):
    _, headers = alice
    client.post(
        "/media",
        json={"media_type": "tv_show", "title_id": catalog_title_id("tv_show", 70523, "Dark"), "status": "watching"},
        headers=headers,
    )

    from renar_backend.database import SessionLocal

    def boom(db, title):
        raise RuntimeError("TMDB down")

    monkeypatch.setattr(notifier, "sync_show_episodes", boom)

    db = SessionLocal()
    try:
        n = notifier.sync_episode_history(db)
    finally:
        db.close()

    # exception must be caught; len(titles) still returned
    assert n == 1


def test_sync_episode_history_failed_title_does_not_break_the_next(client, alice, monkeypatch):
    """A failed database write leaves the session unusable until rolled back;
    the title after it must still sync."""
    _, headers = alice
    for tmdb_id in (70523, 70524):
        body = {
            "media_type": "tv_show",
            "title_id": catalog_title_id("tv_show", tmdb_id, f"Show {tmdb_id}"),
            "status": "watching",
        }
        client.post("/media", json=body, headers=headers)

    from renar_backend.database import SessionLocal
    from renar_backend.models import Episode

    done = []

    def first_fails(db, title):
        if not done:
            done.append("failed")
            db.add(Episode(title_id=-1, season=1, episode_number=1))
            db.flush()
        db.query(Episode).count()
        done.append("synced")

    monkeypatch.setattr(notifier, "sync_show_episodes", first_fails)
    db = SessionLocal()
    try:
        assert notifier.sync_episode_history(db) == 2
    finally:
        db.close()
    assert done == ["failed", "synced"]
