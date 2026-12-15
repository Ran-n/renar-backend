#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 08:55:20.566344
Revised: 2026/12/14 03:00:17.211949

What killed test runs leave behind: their Postgres schemas (``renar_test_*``
from tests/conftest.py, ``renar_itest_*`` from _test_server.py) and their
Temp entries (``renar-tests-*``, ``renar-itest-*``). Never imported by the
app. The migration tests' throwaway schemas (``renar_mig_*``) are swept the
same way.

A run owns its schema through a session-level Postgres advisory lock keyed
on the schema's name, held on one open connection for as long as the
process lives (``take``), or for one block (``owned``); Postgres lets go of
it when the process dies, however it dies. A schema must be owned before
it is created, so a sweep can't see it unowned. ``sweep`` drops each matching schema whose lock it can get, so a run
in progress in another window is never touched. Only one sweep runs at a
time (its own lock); a second one just returns. Temp entries go once they
are over a day old and Windows lets them be removed. A removal that fails
is logged and never raises.
"""

import logging
import re
import shutil
import tempfile
import time
from collections.abc import Iterator
from contextlib import contextmanager
from pathlib import Path

from sqlalchemy import create_engine, text
from sqlalchemy.engine import Connection
from sqlalchemy.pool import NullPool

_log = logging.getLogger(__name__)

SCHEMA_RE = re.compile(r"^renar_(?:i?test|mig)_([0-9a-f]{8})$")
TEMP_PREFIXES = ("renar-tests-", "renar-itest-")
TEMP_MAX_AGE_SECONDS = 24 * 60 * 60
# advisory-lock namespaces: one per kind of test schema, one for the sweep
_LOCK_CLASS = {"renar_test": 0x52454E41, "renar_itest": 0x52454E49, "renar_mig": 0x52454E4D}
_SWEEP_CLASS = 0x52454E53
_DROP_WAIT_MS = 2000

_held: list[Connection] = []  # kept open for the life of the process


def lock_key(schema: str) -> tuple[int, int]:
    """The two-int advisory-lock key of a test schema: its kind's namespace
    and its hex suffix as a signed 32-bit number."""
    match = SCHEMA_RE.match(schema)
    if match is None:
        raise ValueError(f"not a test schema name: {schema!r}")
    value = int(match.group(1), 16)
    return _LOCK_CLASS[schema.rsplit("_", 1)[0]], value - (1 << 32) if value >= 1 << 31 else value


def _connect(url: str) -> Connection:
    return create_engine(url, poolclass=NullPool).connect()


def _lock(conn: Connection, schema: str) -> None:
    conn.execute(text("SELECT pg_advisory_lock(:a, :b)"), dict(zip("ab", lock_key(schema), strict=True)))
    conn.commit()


def take(url: str, schema: str) -> None:
    """Hold ``schema``'s lock until this process ends."""
    conn = _connect(url)
    _lock(conn, schema)
    _held.append(conn)


@contextmanager
def owned(url: str, schema: str) -> Iterator[None]:
    """Hold ``schema``'s lock for the block only: for a schema a test makes and
    drops itself. Closing the connection releases the lock."""
    engine = create_engine(url, poolclass=NullPool)
    try:
        with engine.connect() as conn:
            _lock(conn, schema)
            yield
    finally:
        engine.dispose()


def _drop_if_free(conn: Connection, schema: str) -> bool:
    key = dict(zip("ab", lock_key(schema), strict=True))
    if not conn.execute(text("SELECT pg_try_advisory_lock(:a, :b)"), key).scalar():
        return False
    try:
        conn.execute(text(f'DROP SCHEMA IF EXISTS "{schema}" CASCADE'))
        conn.commit()
    finally:
        conn.execute(text("SELECT pg_advisory_unlock(:a, :b)"), key)
        conn.commit()
    return True


def _try_drop(conn, schema: str) -> bool:
    """Drop one leftover schema if nobody holds it; a failure is logged, never
    stops the sweep of the rest."""
    try:
        return _drop_if_free(conn, schema)
    except Exception:
        conn.rollback()
        _log.warning("couldn't drop leftover test schema %s", schema, exc_info=True)
        return False


def sweep_schemas(url: str) -> list[str]:
    """Drop the test schemas nobody holds; returns the ones dropped."""
    dropped: list[str] = []
    try:
        with _connect(url) as conn:
            if not conn.execute(text("SELECT pg_try_advisory_lock(:a, 0)"), {"a": _SWEEP_CLASS}).scalar():
                return dropped  # another run is sweeping
            # a schema still in use (a run from before these locks) is skipped, not waited on
            conn.execute(text(f"SET lock_timeout = '{_DROP_WAIT_MS}ms'"))
            names = conn.execute(text("SELECT nspname FROM pg_namespace")).scalars().all()
            conn.commit()
            dropped = [schema for schema in filter(SCHEMA_RE.match, names) if _try_drop(conn, schema)]
    except Exception:
        _log.warning("leftover test schemas not swept", exc_info=True)
    if dropped:
        _log.info("dropped %d leftover test schemas: %s", len(dropped), ", ".join(dropped))
    return dropped


def _remove(path: Path) -> None:
    if path.is_dir():
        shutil.rmtree(path)
    else:
        path.unlink()


def sweep_temp(folder: Path | None = None, now: float | None = None) -> list[Path]:
    """Remove ``renar-tests-*`` / ``renar-itest-*`` entries over a day old;
    one Windows says is in use stays. Returns the ones removed."""
    folder = folder or Path(tempfile.gettempdir())
    cutoff = (now or time.time()) - TEMP_MAX_AGE_SECONDS
    removed: list[Path] = []
    for path in folder.iterdir():
        if not path.name.startswith(TEMP_PREFIXES):
            continue
        try:
            if path.lstat().st_mtime >= cutoff:
                continue
            _remove(path)
            removed.append(path)
        except PermissionError:
            _log.debug("leftover %s is in use; kept", path)
        except OSError:
            _log.warning("couldn't remove leftover %s", path, exc_info=True)
    if removed:
        _log.info("removed %d leftover test entries from %s", len(removed), folder)
    return removed


def take_and_sweep(url: str, schema: str) -> None:
    """What a test run does before creating ``schema``: own it, then clear
    what killed runs left."""
    take(url, schema)
    sweep_schemas(url)
    sweep_temp()
