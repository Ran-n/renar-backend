#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/29 16:08:00.290291
Revised: 2026/12/09 18:01:19.402650

The migrations that enforce the audit's schema fixes, run against legacy data.

Each test builds a throwaway schema with ``alembic upgrade`` to the revision
just before the change, plants the rows the old schema allowed, then runs the
real upgrade or downgrade in a child process and checks the result.
"""

import os
import subprocess
import sys
import uuid
from collections.abc import Iterator
from contextlib import contextmanager
from datetime import UTC, datetime

import pytest
from _migration_helpers import ROOT, schema_url
from conftest import _PG_BASE_URL
from sqlalchemy import Engine, create_engine, text

pytestmark = pytest.mark.regression

BEFORE_BIGINT = "e9b27d5a1c48"  # parent of e8a69e2d19d3 (users.total_watch_minutes -> bigint)
# parent of bdf88cc997c5, whose downgrade recomputes every total from the watches
BEFORE_CORRECTIONS = "e3a7c5b2d9f4"
BEFORE_NULLS = "e8a69e2d19d3"  # parent of 46cd91af5c18 (endpoint stats, comment checks)
BEFORE_INDEXES = "46cd91af5c18"  # parent of d6d9719582e2 (redundant indexes dropped)


def _alembic(schema: str, *args: str) -> subprocess.CompletedProcess:
    return subprocess.run(  # fixed argv, no shell
        [sys.executable, "-m", "alembic", *args],
        cwd=ROOT,
        env={**os.environ, "DATABASE_URL": schema_url(schema)},
        capture_output=True,
        text=True,
        timeout=600,
        check=False,
    )


@contextmanager
def _schema_at(revision: str) -> Iterator[tuple[str, Engine]]:
    """A throwaway schema migrated up to ``revision``, dropped afterwards."""
    schema = f"renar_fix_{uuid.uuid4().hex[:8]}"
    admin = create_engine(_PG_BASE_URL)
    with admin.begin() as conn:
        conn.execute(text(f'CREATE SCHEMA "{schema}"'))
    engine = create_engine(schema_url(schema))
    try:
        result = _alembic(schema, "upgrade", revision)
        assert result.returncode == 0, result.stderr[-4000:]
        yield schema, engine
    finally:
        engine.dispose()
        with admin.begin() as conn:
            conn.execute(text(f'DROP SCHEMA IF EXISTS "{schema}" CASCADE'))
        admin.dispose()


def _user(conn, name: str) -> int:
    # From migration 872c8f8d95b8 on, every account carries its username key.
    keyed = conn.execute(
        text(
            "SELECT 1 FROM information_schema.columns WHERE table_schema = current_schema() "
            "AND table_name = 'users' AND column_name = 'username_key'"
        )
    ).first()
    columns, values = ("username_key, ", ":name, ") if keyed else ("", "")
    return conn.execute(
        text(
            f"INSERT INTO users (username, {columns}email, password_hash, created_at) "
            f"VALUES (:name, {values}:mail, 'x', now()) RETURNING id"
        ),
        {"name": name, "mail": f"{name}@example.test"},
    ).scalar_one()


def _title(conn) -> int:
    return conn.execute(
        text(
            "INSERT INTO titles (media_type, title, created_at, updated_at) "
            "VALUES ('film', 'Heat', now(), now()) RETURNING id"
        )
    ).scalar_one()


def _comment(conn, user_id: int, **scope) -> int:
    values = {"user_id": user_id, "text": "hi", "created_at": datetime.now(UTC), **scope}
    columns = ", ".join(values)
    params = ", ".join(f":{key}" for key in values)
    return conn.execute(text(f"INSERT INTO comments ({columns}) VALUES ({params}) RETURNING id"), values).scalar_one()


def _has_constraint(engine: Engine, name: str) -> bool:
    with engine.connect() as conn:
        return conn.execute(
            text("SELECT EXISTS (SELECT 1 FROM pg_constraint WHERE conname = :n AND conrelid = 'comments'::regclass)"),
            {"n": name},
        ).scalar_one()


def _has_index(engine: Engine, name: str) -> bool:
    with engine.connect() as conn:
        return conn.execute(text("SELECT to_regclass(:n) IS NOT NULL"), {"n": name}).scalar_one()


def _column_type(engine: Engine, table: str, column: str) -> str:
    with engine.connect() as conn:
        return conn.execute(
            text(
                "SELECT data_type FROM information_schema.columns "
                "WHERE table_schema = current_schema() AND table_name = :t AND column_name = :c"
            ),
            {"t": table, "c": column},
        ).scalar_one()


# ---------------------------------------------------------------------------
# comments: a reply's scope copy is cleared; a title-less root stops the upgrade
# ---------------------------------------------------------------------------


def test_upgrade_clears_a_reply_scope_copy_and_keeps_the_roots_scope():
    with _schema_at(BEFORE_NULLS) as (schema, engine):
        with engine.begin() as conn:
            user = _user(conn, "root_owner")
            title = _title(conn)
            root = _comment(conn, user, title_id=title, season=1, episode=2)
            _comment(conn, user, parent_id=root, title_id=title, season=1, episode=2)
        result = _alembic(schema, "upgrade", "head")
        assert result.returncode == 0, result.stderr[-4000:]
        with engine.connect() as conn:
            rows = conn.execute(text("SELECT title_id, season, episode FROM comments ORDER BY id")).all()
        assert rows[0] == (title, 1, 2)
        assert rows[1] == (None, None, None)
        assert _has_constraint(engine, "ck_comments_reply_unscoped")


def test_upgrade_stops_when_a_root_comment_has_no_title_and_changes_nothing():
    with _schema_at(BEFORE_NULLS) as (schema, engine):
        with engine.begin() as conn:
            _comment(conn, _user(conn, "orphan_owner"))
        result = _alembic(schema, "upgrade", "head")
        assert result.returncode != 0
        assert "root comments with no title" in result.stderr
        assert not _has_constraint(engine, "ck_comments_root_has_title")
        with engine.connect() as conn:
            assert conn.execute(text("SELECT count(*) FROM comments")).scalar_one() == 1


# ---------------------------------------------------------------------------
# endpoint_stats: split anonymous rows are merged, then the key is NULLS NOT DISTINCT
# ---------------------------------------------------------------------------


def test_upgrade_merges_split_anonymous_endpoint_rows_into_one():
    with _schema_at(BEFORE_NULLS) as (schema, engine):
        with engine.begin() as conn:
            for count, seen in ((3, "2026-01-01"), (4, "2026-02-01")):
                conn.execute(
                    text(
                        "INSERT INTO endpoint_stats (method, path, user_id, count, last_at) "
                        "VALUES ('GET', '/media/{item_id}', NULL, :c, :t)"
                    ),
                    {"c": count, "t": seen},
                )
        result = _alembic(schema, "upgrade", "head")
        assert result.returncode == 0, result.stderr[-4000:]
        with engine.connect() as conn:
            rows = conn.execute(text("SELECT count, last_at::date::text FROM endpoint_stats")).all()
        assert rows == [(7, "2026-02-01")]


# ---------------------------------------------------------------------------
# users.total_watch_minutes: bigint; a downgrade refuses a value int can't hold
# ---------------------------------------------------------------------------


def test_downgrade_refuses_a_total_too_big_for_integer_and_keeps_the_column():
    # from below the watch corrections: their downgrade would recompute the total to 0 first
    with _schema_at(BEFORE_CORRECTIONS) as (schema, engine):
        with engine.begin() as conn:
            _user(conn, "marathoner")
            conn.execute(text("UPDATE users SET total_watch_minutes = 2147483648"))
        result = _alembic(schema, "downgrade", BEFORE_BIGINT)
        assert result.returncode != 0
        kind = _column_type(engine, "users", "total_watch_minutes")
        assert kind == "bigint"


def test_downgrade_restores_integer_when_every_total_fits():
    with _schema_at("head") as (schema, engine):
        with engine.begin() as conn:
            _user(conn, "modest")
        result = _alembic(schema, "downgrade", BEFORE_BIGINT)
        assert result.returncode == 0, result.stderr[-4000:]
        kind = _column_type(engine, "users", "total_watch_minutes")
        assert kind == "integer"


# ---------------------------------------------------------------------------
# redundant single-column indexes: dropped on upgrade, restored on downgrade
# ---------------------------------------------------------------------------


def test_upgrade_drops_the_redundant_indexes_and_downgrade_restores_them():
    with _schema_at(BEFORE_INDEXES) as (schema, engine):
        assert _has_index(engine, "ix_titles_media_type")
        result = _alembic(schema, "upgrade", "head")
        assert result.returncode == 0, result.stderr[-4000:]
        assert not _has_index(engine, "ix_titles_media_type")
        assert not _has_index(engine, "ix_comment_likes_comment_id")
        result = _alembic(schema, "downgrade", BEFORE_INDEXES)
        assert result.returncode == 0, result.stderr[-4000:]
        assert _has_index(engine, "ix_titles_media_type")
