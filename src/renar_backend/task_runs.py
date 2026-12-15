#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/07/17 00:00:00.000000
Revised: 2026/12/15 15:41:10.657623

Periodic-task tracking: each background task (see TASKS) is independently
enabled, independently scheduled, and reports its own run status — one
upserted row per task_key in the periodic_task_runs table. Nothing is
grouped under a shared toggle or a shared interval: episode_check and
episode_history_sync used to ride one flag and one poll interval, which
meant you couldn't pause or reschedule the episode-history backfill without
also affecting notifications.

Public surface:
- `is_enabled(task_key)` / `get_interval_minutes(task_key)` — short-TTL
  cached reads; used by the task loops (books_periodic.py, social/notifier.py)
  and site_cli.py (same pattern as site_settings.current()).
- `enable_task(task_key)` / `disable_task(task_key)` / `set_interval_minutes(task_key, minutes)`
  — admin writes; invalidate the cache.
- `switch(task_key, enabled=…)` / `change_interval(task_key, minutes)` — the
  same writes for a task key an operator typed (the admin page, the
  ``site-task`` and ``site-task-interval`` commands): refused when the key or
  the interval isn't one.
- `record_run(task_key, started_at, status, detail)` — upsert the outcome of
  a run. Never raises — a tracking failure must not take down the task loop.
- `list_runs()` — every task's current row, for the admin page; raises when
  the table can't be read.
"""

import logging
import time
from dataclasses import dataclass
from datetime import datetime

from sqlalchemy.dialects.postgresql import insert

from .database import SessionLocal
from .models import PeriodicTaskRun, utcnow
from .negative_cache import failed_load_stamp
from .refusal import ActionRefused

_log = logging.getLogger(__name__)


@dataclass(frozen=True)
class TaskSpec:
    key: str
    label: str
    desc: str
    group: str  # visual grouping on the admin page, e.g. "TV Shows"
    interval_minutes: int  # default poll interval; overridable per task in the DB


# Order here is the order the admin page lists them in (grouped by `group`,
# in first-seen order).
TASKS: list[TaskSpec] = [
    TaskSpec(
        "episode_check",
        "Episode check",
        "Poll TMDB for new episodes on tracked shows and create notifications.",
        "TV Shows",
        360,
    ),
    TaskSpec(
        "episode_history_sync",
        "Episode history sync",
        "Backfill the episodes table for tracked, non-dropped shows.",
        "TV Shows",
        360,
    ),
    TaskSpec(
        "film_check",
        "Film release check",
        "Poll TMDB for upcoming release dates on tracked want-to-watch films.",
        "Films",
        360,
    ),
    TaskSpec(
        "strike_cleanup",
        "Strike cleanup",
        "Drop abuse-strike rows nobody has touched in 30 days.",
        "Security",
        60,
    ),
    TaskSpec(
        "email_confirmation_cleanup",
        "Email confirmation cleanup",
        "Delete accounts that never confirmed their email within the days set on Site Settings.",
        "Security",
        360,
    ),
    TaskSpec(
        "export_cleanup",
        "Export cleanup",
        "Delete ready personal-data exports past their account's expiry window "
        "(free: 7 days, premium: 1 day) so the files don't sit on disk indefinitely.",
        "Security",
        360,
    ),
    TaskSpec(
        "tmdb_metadata_resync",
        "TMDB metadata resync",
        "Refresh poster/backdrop/details for every tracked title, so a poster TMDB "
        "later changes upstream eventually reaches us — unlike episode_check and "
        "film_check, this covers completed/dropped/ended titles too.",
        "General",
        2880,
    ),
    TaskSpec(
        "account_purge",
        "Account purge",
        "Permanently delete accounts past their self-requested deletion grace period, "
        "forget released usernames past their cooldown, and delete moderation decisions "
        "6 months after their measure ended.",
        "Security",
        360,
    ),
    TaskSpec(
        "title_gc",
        "Title cleanup",
        "Delete stub titles that an answer showed (search, trending, details) and that no "
        "library entry, comment, review, list, rating or link keeps, once they were not seen "
        "for 30 days; then forget people no title references.",
        "General",
        1440,
    ),
    TaskSpec(
        "unmatched_title_retry",
        "Unmatched title retry",
        "Re-attempt a TMDB match for every title that came out of an import "
        "unmatched (no poster, no episode tracking), so a stuck entry heals on "
        "its own instead of needing the user to re-import or relink it by hand.",
        "General",
        360,
    ),
    TaskSpec(
        "adaptations_refresh",
        "Adaptations refresh",
        "Ask Wikidata again which films and series are based on which books, for the "
        "titles whose links are 30 days old (oldest first, 200 a run).",
        "Books",
        1440,
    ),
    TaskSpec(
        "book_edition_guess",
        "Book edition guess",
        "Guess the edition of books added while Open Library was down, in their "
        "reader's language (oldest first, 200 a run; stops while Open Library is down).",
        "Books",
        1440,
    ),
]

_TASKS_BY_KEY = {t.key: t for t in TASKS}

# The poll intervals an operator may set, in minutes.
INTERVAL_MIN = 1
INTERVAL_MAX = 10080  # one week


@dataclass(frozen=True)
class _TaskState:
    enabled: bool
    interval_minutes: int


_CACHE_TTL = 5.0
_state_cache: dict[str, _TaskState] | None = None
_state_cache_ts = 0.0


def _defaults() -> dict[str, _TaskState]:
    return {t.key: _TaskState(True, t.interval_minutes) for t in TASKS}


def _load_state() -> dict[str, _TaskState]:
    state = _defaults()
    with SessionLocal() as db:
        rows = db.query(PeriodicTaskRun.task_key, PeriodicTaskRun.enabled, PeriodicTaskRun.interval_minutes).all()
    for key, enabled, interval in rows:
        spec = _TASKS_BY_KEY.get(key)
        default_interval = spec.interval_minutes if spec else 60
        state[key] = _TaskState(enabled, interval if interval is not None else default_interval)
    return state


def _default_interval(task_key: str) -> int:
    spec = _TASKS_BY_KEY.get(task_key)
    return spec.interval_minutes if spec else 60


def _state(task_key: str) -> _TaskState:
    """The task's state. A failed load keeps the last state that loaded; when
    none ever loaded, the state is None and the task is reported disabled, so
    a task the DB disabled never starts while the DB can't be read. The load is
    retried once per FAILURE_TTL, from the stamp alone (a failed load leaves
    the cache empty)."""
    global _state_cache, _state_cache_ts
    now = time.time()
    if now - _state_cache_ts >= _CACHE_TTL:
        try:
            _state_cache = _load_state()
            _state_cache_ts = now
        except Exception:
            _log.exception("could not load periodic task state; keeping the last known state")
            _state_cache_ts = failed_load_stamp(now, _CACHE_TTL)
    if _state_cache is None:
        return _TaskState(False, _default_interval(task_key))
    return _state_cache.get(task_key) or _TaskState(True, _default_interval(task_key))


def is_enabled(task_key: str) -> bool:
    """Whether `task_key` should run, refreshed from the DB at most every 5s.

    False while the state has never loaded (the DB unreachable from the start):
    no task runs until it can be read. A key missing from a loaded state is a
    task never toggled, so it runs with its default.
    """
    return _state(task_key).enabled


def get_interval_minutes(task_key: str) -> int:
    """Minutes between runs of `task_key`, refreshed at most every 5s."""
    return _state(task_key).interval_minutes


def _invalidate() -> None:
    global _state_cache_ts
    _state_cache_ts = 0.0


def _write_task_fields(task_key: str, **fields) -> None:
    """Upsert the task's row with ``fields`` and drop the cached state."""
    _upsert(task_key, **fields)
    _invalidate()


def _upsert(task_key: str, **fields) -> None:
    """One INSERT … ON CONFLICT: two first writes of a task's row (a toggle and a
    run's record) can't both insert it and fail on its key."""
    with SessionLocal() as db:
        statement = insert(PeriodicTaskRun).values(task_key=task_key, **fields)
        db.execute(statement.on_conflict_do_update(index_elements=[PeriodicTaskRun.task_key], set_=fields))
        db.commit()


def enable_task(task_key: str) -> None:
    _write_task_fields(task_key, enabled=True)


def disable_task(task_key: str) -> None:
    _write_task_fields(task_key, enabled=False)


def set_interval_minutes(task_key: str, minutes: int) -> None:
    _write_task_fields(task_key, interval_minutes=minutes)


def require_known(task_key: str) -> None:
    if task_key not in _TASKS_BY_KEY:
        raise ActionRefused(422, "Unknown periodic task")


def switch(task_key: str, *, enabled: bool) -> None:
    """Turn a task on or off."""
    require_known(task_key)
    if enabled:
        enable_task(task_key)
    else:
        disable_task(task_key)


def change_interval(task_key: str, minutes: int) -> None:
    """Set a task's poll interval, within INTERVAL_MIN..INTERVAL_MAX."""
    require_known(task_key)
    if not INTERVAL_MIN <= minutes <= INTERVAL_MAX:
        raise ActionRefused(422, f"The interval must be {INTERVAL_MIN}-{INTERVAL_MAX} minutes")
    set_interval_minutes(task_key, minutes)


def record_run(task_key: str, started_at: datetime, status: str, *, detail: str) -> None:
    """Upsert the latest outcome for `task_key`. Never raises — a tracking
    failure must not take down the task loop that called it."""
    try:
        _upsert(task_key, last_started_at=started_at, last_finished_at=utcnow(), last_status=status, last_detail=detail)
    except Exception:
        _log.exception("could not record periodic task run for %s", task_key)


def list_runs() -> dict[str, PeriodicTaskRun]:
    """All recorded task rows, keyed by task_key. A missing key means the
    task has never been toggled or run — treat it as enabled with defaults. A
    failed read raises: an empty answer would show every task as enabled and
    never run."""
    with SessionLocal() as db:
        rows = db.query(PeriodicTaskRun).all()
        db.expunge_all()
        return {r.task_key: r for r in rows}
