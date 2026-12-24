#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/25 09:25:35.577257
Revised: 2026/12/24 20:21:41.881873

Migration c4f1a8d2e6b3 on a database that already holds what it guards
against: rows that break the new CHECK constraints and totals that drifted.
It must repair them before adding the constraints (a bad row would fail the
migration on a real server), rebuild the totals, and downgrade back to the
schema and triggers it started from. And it runs while the server does: it
must neither cancel a request's transaction nor count around it, and leave
nothing behind when it can't get its locks.
"""

import importlib.util
import os
import subprocess
import sys
import time
import uuid
from collections.abc import Callable, Iterator
from concurrent.futures import Future, ThreadPoolExecutor
from pathlib import Path
from types import ModuleType

import pytest
from _waits import PATIENCE_S
from alembic.migration import MigrationContext
from alembic.operations import Operations
from conftest import _PG_BASE_URL
from sqlalchemy import CheckConstraint, Connection, Engine, create_engine, text
from sqlalchemy.exc import IntegrityError, OperationalError

from renar_backend import _test_leftovers
from renar_backend.database import Base

pytestmark = pytest.mark.regression

_ROOT = Path(__file__).resolve().parent.parent
_BEFORE, _AFTER = "f3a9c6e2b8d1", "c4f1a8d2e6b3"

_SEED = """
INSERT INTO users (id, username, email, password_hash, language, banned, verified, verification_requested, created_at)
SELECT n, 'u' || n, 'u' || n || '@example.com', 'x', 'en', false, false, false, now() FROM generate_series(1, 3) n;
INSERT INTO titles (id, media_type, title, runtime_minutes, created_at, updated_at)
VALUES (1, 'film', 'Old', 90, now(), now()), (2, 'film', 'New', 200, now(), now());
INSERT INTO media_items (id, user_id, title_id, status, rating, episodes_watched, is_favorite, created_at, updated_at)
VALUES (1, 1, 1, 'completed', 150, 0, false, now(), now()), (2, 2, 1, 'completed', 0, 0, false, now(), now());
INSERT INTO episode_watches (id, media_item_id, season, episode, rating, watched_at)
VALUES (1, 1, 1, 1, 60, now()), (2, 1, 1, 2, -5, now());
INSERT INTO watch_events (id, media_item_id, rating, watched_at) VALUES (1, 1, 101, now()), (2, 1, NULL, now());
INSERT INTO reviews (id, user_id, title_id, text, rating, created_at, updated_at)
VALUES (1, 1, 1, 'a', 0, now(), now()), (2, 2, 1, 'b', 900, now(), now());
INSERT INTO comments (id, user_id, title_id, text, created_at) VALUES (1, 1, 1, 'c', now());
INSERT INTO comment_likes (id, comment_id, user_id, value) VALUES (1, 1, 1, 7), (2, 1, 2, -3), (3, 1, 3, 0);
INSERT INTO follows (id, follower_id, followed_id, created_at) VALUES (1, 1, 1, now()), (2, 1, 2, now());
UPDATE media_items SET title_id = 2 WHERE id = 1;
INSERT INTO users (id, username, email, pending_email, password_hash, language, banned, verified,
                   verification_requested, created_at)
SELECT n, 'u' || n, 'u' || n || '@example.com', 'new' || n || '@example.com', 'x', 'en', false, false, false, now()
FROM generate_series(4, 5) n;
INSERT INTO email_confirmation_codes (user_id, code_hash, purpose, created_at, expires_at, consumed_at)
VALUES (4, 'x', 'register', now(), now(), now()), (4, 'x', 'change_authorize', now(), now(), NULL),
       (5, 'x', 'register', now(), now(), NULL);
"""

_FUNCTIONS = "SELECT proname, prosrc FROM pg_proc p JOIN pg_namespace n ON n.oid = p.pronamespace WHERE n.nspname = :s"
_TRIGGERS = """
SELECT t.tgname, replace(pg_get_triggerdef(t.oid), :s || '.', '') FROM pg_trigger t
JOIN pg_class c ON c.oid = t.tgrelid JOIN pg_namespace n ON n.oid = c.relnamespace
WHERE n.nspname = :s AND NOT t.tgisinternal
"""
_CHECKS = """
SELECT conname FROM pg_constraint c JOIN pg_namespace n ON n.oid = c.connamespace
WHERE n.nspname = :s AND contype = 'c'
"""
# the moved entry's rating (150, now 100) and its one valid episode rating
# belong to title 2; the zero rating counts nowhere
_EXPECTED_TOTALS = {
    "SELECT id, total_watch_minutes FROM users ORDER BY id": [(1, 200), (2, 90), (3, 0), (4, 0), (5, 0)],
    "SELECT id, rating_sum, rating_count FROM titles ORDER BY id": [(1, 0, 0), (2, 100, 1)],
    "SELECT title_id, season, episode, rating_sum, rating_count FROM episode_rating_aggregates": [(2, 1, 1, 60, 1)],
}
_EXPECTED_ROWS = {
    "SELECT id, rating FROM media_items ORDER BY id": [(1, 100), (2, None)],
    "SELECT id, rating FROM episode_watches ORDER BY id": [(1, 60), (2, None)],
    "SELECT id, rating FROM watch_events ORDER BY id": [(1, 100), (2, None)],
    "SELECT id, rating FROM reviews ORDER BY id": [(1, 1), (2, 100)],
    "SELECT id, value FROM comment_likes ORDER BY id": [(1, 1), (2, -1)],
    "SELECT id FROM follows": [(2,)],
    # 4 had confirmed before asking for another address, 5 never did
    "SELECT id, email_confirmed FROM users WHERE pending_email IS NOT NULL ORDER BY id": [(4, True), (5, False)],
    "SELECT total_users FROM app_counters": [(1,)],
}


class _Database:
    def __init__(self, schema: str) -> None:
        self.schema = schema
        self.url = f"{_PG_BASE_URL}?options=-csearch_path%3D{schema}"
        self.engine: Engine = create_engine(self.url)

    def alembic(self, command: str, revision: str) -> None:
        result = subprocess.run(  # fixed argv, no shell
            [sys.executable, "-m", "alembic", command, revision],
            cwd=_ROOT,
            env={**os.environ, "DATABASE_URL": self.url},
            capture_output=True,
            text=True,
            timeout=600,
            check=False,
        )
        assert result.returncode == 0, f"alembic {command} {revision} failed:\n{result.stderr[-4000:]}"

    def rows(self, sql: str) -> list[tuple]:
        with self.engine.connect() as conn:
            return [tuple(r) for r in conn.execute(text(sql), {"s": self.schema} if ":s" in sql else {})]

    def execute(self, sql: str) -> None:
        with self.engine.begin() as conn:
            conn.execute(text(sql))

    def trigger_code(self) -> tuple[set, set]:
        return set(self.rows(_FUNCTIONS)), set(self.rows(_TRIGGERS))

    def checks(self) -> set:
        return {name for (name,) in self.rows(_CHECKS)}


def _model_checks() -> set:
    return {
        c.name
        for t in Base.metadata.tables.values()
        for c in t.constraints
        if isinstance(c, CheckConstraint) and c.name
    }


@pytest.fixture
def database() -> Iterator[_Database]:
    schema = f"renar_mig_{uuid.uuid4().hex[:8]}"
    with _test_leftovers.owned(_PG_BASE_URL, schema):  # owned before it exists: a sweep can't take it
        admin = create_engine(_PG_BASE_URL)
        with admin.begin() as conn:
            conn.execute(text(f'CREATE SCHEMA "{schema}"'))
        database = _Database(schema)
        try:
            yield database
        finally:
            database.engine.dispose()
            with admin.begin() as conn:
                conn.execute(text(f'DROP SCHEMA IF EXISTS "{schema}" CASCADE'))
            admin.dispose()


def test_upgrade_repairs_rows_and_totals_and_downgrade_restores(database: _Database):
    database.alembic("upgrade", _BEFORE)
    before = database.trigger_code(), database.checks()
    database.execute(_SEED)

    database.alembic("upgrade", _AFTER)

    for sql, expected in (_EXPECTED_ROWS | _EXPECTED_TOTALS).items():
        assert database.rows(sql) == expected, sql
    with pytest.raises(IntegrityError, match="ck_media_item_rating_range"):
        database.execute("UPDATE media_items SET rating = 101 WHERE id = 1")

    # the new triggers keep the totals right from here on
    database.execute("UPDATE media_items SET title_id = 1 WHERE id = 1")
    assert database.rows("SELECT id, rating_sum, rating_count FROM titles ORDER BY id") == [(1, 100, 1), (2, 0, 0)]
    assert database.rows("SELECT total_watch_minutes FROM users WHERE id = 1") == [(90,)]

    database.alembic("downgrade", _BEFORE)
    assert (database.trigger_code(), database.checks()) == before

    database.alembic("upgrade", "head")  # and up again
    # the drift check in test_migrations.py doesn't compare CHECKs
    assert _model_checks() == database.checks()


# ---------- while the server runs ----------


def _migration() -> ModuleType:
    (path,) = (_ROOT / "alembic" / "versions").glob(f"{_AFTER}_*.py")
    spec = importlib.util.spec_from_file_location("title_id_triggers_migration", path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def _run(database: _Database, step: str, migration: ModuleType) -> None:
    """One direction in a single transaction, as alembic runs it."""
    with database.engine.begin() as conn, Operations.context(MigrationContext.configure(conn)):
        getattr(migration, step)()


def _wait_for_a_blocked_migration(database: _Database, done: Future) -> None:
    waiting = """
    SELECT 1 FROM pg_locks l JOIN pg_class c ON c.oid = l.relation JOIN pg_namespace n ON n.oid = c.relnamespace
    WHERE n.nspname = :s AND NOT l.granted
    UNION ALL SELECT 1 FROM pg_locks WHERE locktype = 'transactionid' AND NOT granted
    """
    deadline = time.monotonic() + PATIENCE_S
    while not database.rows(waiting):
        assert not done.done(), done.exception()
        assert time.monotonic() < deadline
        time.sleep(0.02)


def _under(database: _Database, step: str, request: Callable[[Connection], Iterator[None]]) -> None:
    """Run `step` against a request's open transaction: `request` yields where
    the migration should start and go on until something blocks it."""
    migration = _migration()
    with ThreadPoolExecutor(1) as pool, database.engine.connect() as conn:
        steps = request(conn)
        next(steps)
        done = pool.submit(_run, database, step, migration)
        _wait_for_a_blocked_migration(database, done)
        next(steps, None)
        conn.commit()
        done.result(timeout=PATIENCE_S)


def _delete_entry(conn: Connection) -> Iterator[None]:
    """DELETE /media, in an order that met the migration's halfway."""
    conn.execute(text("UPDATE media_items SET rating = 70 WHERE id = 1"))
    yield
    conn.execute(text("DELETE FROM comment_likes WHERE id = 1"))
    conn.execute(text("DELETE FROM episode_watches WHERE media_item_id = 1"))


def _read_then_write(conn: Connection) -> Iterator[None]:
    conn.execute(text("SELECT id FROM media_items"))
    yield
    conn.execute(text("UPDATE comment_likes SET value = 1 WHERE id = 1"))
    conn.execute(text("UPDATE media_items SET rating = 70 WHERE id = 1"))


def _lock_a_user(conn: Connection) -> Iterator[None]:
    conn.execute(text("SELECT id FROM users WHERE id = 1 FOR UPDATE"))
    yield
    conn.execute(text("UPDATE media_items SET rating = 70 WHERE id = 1"))


def _rate_an_episode_without_aggregate(conn: Connection) -> Iterator[None]:
    """Its new aggregate row must not collide with the one the rebuild inserts."""
    conn.execute(
        text("""
        INSERT INTO media_items (id, user_id, title_id, status, episodes_watched, is_favorite, created_at, updated_at)
        VALUES (3, 3, 2, 'watching', 1, false, now(), now());
        INSERT INTO episode_watches (id, media_item_id, season, episode, rating, watched_at)
        VALUES (3, 3, 1, 1, 80, now())
        """)
    )
    yield


def _seeded(database: _Database, revision: str) -> None:
    database.alembic("upgrade", _BEFORE)
    database.execute(_SEED)
    if revision != _BEFORE:
        database.alembic("upgrade", revision)


_AGGREGATES_ARE_RIGHT = """
SELECT count(*) FROM (
    SELECT mi.title_id, ew.season, ew.episode, SUM(ew.rating) AS s, COUNT(ew.rating) AS n
    FROM episode_watches ew JOIN media_items mi ON mi.id = ew.media_item_id
    WHERE ew.rating IS NOT NULL GROUP BY 1, 2, 3
) AS fresh FULL JOIN episode_rating_aggregates a USING (title_id, season, episode)
WHERE (COALESCE(s, 0), COALESCE(n, 0)) IS DISTINCT FROM (a.rating_sum, a.rating_count)
"""


@pytest.mark.parametrize(
    "request_", [_delete_entry, _read_then_write, _lock_a_user, _rate_an_episode_without_aggregate]
)
def test_upgrade_waits_for_a_running_request(database: _Database, request_):
    _seeded(database, _BEFORE)
    _under(database, "upgrade", request_)
    assert database.rows(_AGGREGATES_ARE_RIGHT) == [(0,)]
    assert "ck_media_item_rating_range" in database.checks()


@pytest.mark.parametrize("request_", [_delete_entry, _read_then_write])
def test_downgrade_waits_for_a_running_request(database: _Database, request_):
    _seeded(database, _AFTER)
    _under(database, "downgrade", request_)
    assert "ck_media_item_rating_range" not in database.checks()


@pytest.mark.parametrize(("step", "revision"), [("upgrade", _BEFORE), ("downgrade", _AFTER)])
def test_tables_that_stay_busy_fail_the_migration_and_change_nothing(database: _Database, step, revision):
    _seeded(database, revision)
    state = "SELECT id, rating FROM media_items ORDER BY id"
    before = database.trigger_code(), database.checks(), database.rows(state)
    migration = _migration()
    migration._LOCK_ATTEMPTS = 2
    with database.engine.connect() as conn:
        conn.execute(text("SELECT id FROM watch_events"))  # the last-but-one table: the others were locked
        with pytest.raises(OperationalError, match="stayed busy"):
            _run(database, step, migration)
        # nothing stays locked either: both would time out
        database.execute("SET LOCAL lock_timeout = '1s'; LOCK TABLE users, media_items IN EXCLUSIVE MODE")
    assert (database.trigger_code(), database.checks(), database.rows(state)) == before
