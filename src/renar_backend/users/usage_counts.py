#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 00:20:03.611899
Revised: 2026/12/14 19:05:57.360457

The request counters, held in memory and written in batches.

UsageTrackingMiddleware (usage.py) calls `count()` once per tracked request: it adds 1
to a counter keyed by (method, route template, user, day) under a lock, with no database
round trip. `run_flusher()`, started by main.py's lifespan, writes every pending counter
every FLUSH_EVERY_S seconds in one transaction (an upsert per key adding the batch's
count to `endpoint_stats` and, for signed-in calls, `request_days`), and main.py flushes
once more at shutdown. The admin usage pages and the data export therefore run at most
that many seconds behind.

Why: writing per request opened a pooled connection for every tracked call, and every
anonymous call to one route upserts the same row (UNIQUE NULLS NOT DISTINCT), so a burst
of anonymous traffic queued on that row's lock while each waiter held a connection and a
worker thread.

A failed write is logged at ERROR with the number of hits it held, and the batch is kept
and tried again with the next one, so nothing is lost to a short outage. On the
MAX_FAILED_WRITES-th failure in a row the oldest kept batch is dropped, with an ERROR
naming its size, so memory stays bounded. A user deleted before their hits are written
gets them attributed to no one, as the per-request write did.
"""

import logging
import threading
from collections import deque
from dataclasses import dataclass
from datetime import date, datetime
from typing import NamedTuple

import anyio
from sqlalchemy import func, select
from sqlalchemy.dialects.postgresql import insert as pg_insert
from sqlalchemy.orm import Session

from ..database import SessionLocal
from ..models import EndpointStat, RequestDay, User, utcnow
from .import_jobs import log_failure

_log = logging.getLogger(__name__)

FLUSH_EVERY_S = 5.0
MAX_FAILED_WRITES = 3


class Key(NamedTuple):
    method: str
    path: str
    user_id: int | None
    day: date


@dataclass
class Tally:
    count: int
    last_at: datetime

    def add(self, other: Tally) -> None:
        self.count += other.count
        self.last_at = max(self.last_at, other.last_at)


Batch = dict[Key, Tally]


class _Pending:
    """The counters of requests not written yet: added to by every request, swapped out whole by a flush."""

    def __init__(self) -> None:
        self._lock = threading.Lock()
        self._hits: Batch = {}

    def add(self, key: Key, at: datetime) -> None:
        with self._lock:
            tally = self._hits.get(key)
            if tally is None:
                self._hits[key] = Tally(1, at)
            else:
                tally.add(Tally(1, at))

    def take(self) -> Batch:
        with self._lock:
            hits, self._hits = self._hits, {}
        return hits


_pending = _Pending()
_flush_lock = threading.RLock()  # one flush at a time: the flusher and the one at shutdown (re-entered by it)
_kept: deque[Batch] = deque()  # batches whose write failed, oldest first


def count(method: str, path: str, user_id: int | None) -> None:
    """Count one request; written by the next flush."""
    at = utcnow()
    _pending.add(Key(method, path, user_id, at.date()), at)


def flush() -> int:
    """Write every pending counter (and any kept after a failed write) in one
    transaction. Returns how many hits were written."""
    with _flush_lock:
        batches = [*_kept, _pending.take()]
        merged = _merge(batches)
        if not merged:
            return 0
        hits = _size(merged)
        try:
            _write(merged)
        except Exception as exc:
            log_failure(
                _log,
                exc,
                "writing the usage counters failed (%d hit(s)): kept for the next flush",
                hits,
                level=logging.ERROR,
            )
            _keep([b for b in batches if b])
            return 0
        _kept.clear()
        return hits


def flush_at_shutdown() -> int:
    """The last flush, before the process exits. A failed write gets one more
    try; hits still unwritten after that are logged as lost, since no flush
    comes after this one."""
    with _flush_lock:
        written = flush()
        if not _kept:
            return written
        written += flush()  # one final retry of the kept batches
        if _kept:
            _log.error(
                "usage counters: %d hit(s) lost at shutdown, the database write failed twice",
                _size(_merge(list(_kept))),
            )
            _kept.clear()
        return written


async def run_flusher() -> None:
    """Flush every FLUSH_EVERY_S seconds, off the event loop, until cancelled."""
    while True:
        await anyio.sleep(FLUSH_EVERY_S)
        await anyio.to_thread.run_sync(flush)


def _size(batch: Batch) -> int:
    return sum(tally.count for tally in batch.values())


def _merge(batches: list[Batch]) -> Batch:
    merged: Batch = {}
    for batch in batches:
        for key, tally in batch.items():
            if key in merged:
                merged[key].add(tally)
            else:
                merged[key] = Tally(tally.count, tally.last_at)
    return merged


def _keep(batches: list[Batch]) -> None:
    _kept.clear()
    _kept.extend(batches)
    while len(_kept) >= MAX_FAILED_WRITES:
        dropped = _kept.popleft()
        _log.error(
            "usage counters: %d writes failed in a row, dropping the oldest batch (%d hit(s))",
            MAX_FAILED_WRITES,
            _size(dropped),
        )


def _write(batch: Batch) -> None:
    with SessionLocal() as db:
        live = _live_users(db, {key.user_id for key in batch if key.user_id is not None})
        stats: dict[tuple[str, str, int | None], Tally] = {}
        days: dict[tuple[int, date], int] = {}
        for key, tally in batch.items():
            # a user deleted before the write: the hits go to no one, and no per-day row
            user_id = key.user_id if key.user_id in live else None
            stat_key = (key.method, key.path, user_id)
            if stat_key in stats:
                stats[stat_key].add(tally)
            else:
                stats[stat_key] = Tally(tally.count, tally.last_at)
            if user_id is not None:
                days[user_id, key.day] = days.get((user_id, key.day), 0) + tally.count
        _upsert_stats(db, stats)
        _upsert_days(db, days)
        db.commit()


def _live_users(db: Session, user_ids: set[int]) -> set[int]:
    if not user_ids:
        return set()
    return set(db.scalars(select(User.id).where(User.id.in_(user_ids))))


def _upsert_stats(db: Session, stats: dict[tuple[str, str, int | None], Tally]) -> None:
    # sorted, so two writers (another worker process) take the rows' locks in the same order
    rows = [
        {"method": method, "path": path, "user_id": user_id, "count": tally.count, "last_at": tally.last_at}
        for (method, path, user_id), tally in sorted(
            stats.items(), key=lambda item: (item[0][0], item[0][1], item[0][2] or 0)
        )
    ]
    stmt = pg_insert(EndpointStat).values(rows)
    db.execute(
        stmt.on_conflict_do_update(
            constraint="uq_endpoint_stat",
            set_={
                "count": EndpointStat.count + stmt.excluded.count,
                "last_at": func.greatest(EndpointStat.last_at, stmt.excluded.last_at),
            },
        )
    )


def _upsert_days(db: Session, days: dict[tuple[int, date], int]) -> None:
    if not days:
        return
    rows = [{"user_id": user_id, "day": day, "count": n} for (user_id, day), n in sorted(days.items())]
    stmt = pg_insert(RequestDay).values(rows)
    db.execute(
        stmt.on_conflict_do_update(constraint="uq_request_day", set_={"count": RequestDay.count + stmt.excluded.count})
    )
