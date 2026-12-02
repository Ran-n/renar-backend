#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 11:05:00.000000
Revised: 2026/12/01 10:28:45.722514

Migration 9cd265b31149 (item 66): existing watches keep no place; the place and
service columns and their check accept only the combinations the rule allows;
downgrade removes the columns, the table and the enum, and upgrade again works.
Runs the real alembic history in child processes against a throwaway schema.
"""

import os
import subprocess
import sys
import uuid
from datetime import UTC, datetime
from pathlib import Path

import pytest
from conftest import _PG_BASE_URL
from sqlalchemy import create_engine, insert, text
from sqlalchemy.exc import IntegrityError

from renar_backend.database import Base

pytestmark = pytest.mark.regression

_ROOT = Path(__file__).resolve().parent.parent
_BEFORE = "78e8c2a94e02"
_AFTER = "9cd265b31149"


def _schema_url(schema: str) -> str:
    return f"{_PG_BASE_URL}?options=-csearch_path%3D{schema}"


def _alembic(schema: str, *args: str) -> None:
    result = subprocess.run(  # noqa: S603 (fixed argv, no shell)
        [sys.executable, "-m", "alembic", *args],
        cwd=_ROOT,
        env={**os.environ, "DATABASE_URL": _schema_url(schema)},
        capture_output=True,
        text=True,
        timeout=600,
        check=False,
    )
    assert result.returncode == 0, f"alembic {' '.join(args)} failed:\n{result.stderr[-4000:]}"


def test_place_columns_check_and_downgrade_round_trip():
    schema = f"renar_mig_{uuid.uuid4().hex[:8]}"
    admin = create_engine(_PG_BASE_URL)
    with admin.begin() as conn:
        conn.execute(text(f'CREATE SCHEMA "{schema}"'))
    try:
        _alembic(schema, "upgrade", _BEFORE)
        engine = create_engine(_schema_url(schema))
        meta = Base.metadata
        with engine.begin() as conn:
            user_id = conn.execute(
                insert(meta.tables["users"]).values(username="place", email="place@example.com", password_hash="x")
            ).inserted_primary_key[0]
            title_id = conn.execute(
                insert(meta.tables["titles"]).values(media_type="tv_show", title="Place", title_key="place")
            ).inserted_primary_key[0]
            item_id = conn.execute(
                insert(meta.tables["media_items"]).values(user_id=user_id, title_id=title_id, status="watching")
            ).inserted_primary_key[0]
            conn.execute(
                insert(meta.tables["episode_watches"]).values(
                    media_item_id=item_id, season=1, episode=1, watched_at=datetime.now(UTC)
                )
            )
        _alembic(schema, "upgrade", _AFTER)
        with engine.begin() as conn:
            kept = conn.execute(text("SELECT place, provider_id FROM episode_watches")).all()
            assert [tuple(row) for row in kept] == [(None, None)]
            conn.execute(text("INSERT INTO streaming_providers (id, name) VALUES (8901, 'Migrated')"))
            conn.execute(text("UPDATE episode_watches SET place = 'streaming', provider_id = 8901"))
            conn.execute(text("UPDATE episode_watches SET place = 'cinema', provider_id = NULL"))
        for bad in (
            "UPDATE episode_watches SET place = 'streaming', provider_id = NULL",
            "UPDATE episode_watches SET place = 'cinema', provider_id = 8901",
        ):
            with pytest.raises(IntegrityError), engine.begin() as conn:
                conn.execute(text(bad))

        _alembic(schema, "downgrade", _BEFORE)
        with engine.connect() as conn:
            columns = (
                conn.execute(
                    text(
                        "SELECT column_name FROM information_schema.columns "
                        "WHERE table_schema = :schema AND table_name = 'episode_watches'"
                    ),
                    {"schema": schema},
                )
                .scalars()
                .all()
            )
            tables = (
                conn.execute(
                    text(
                        "SELECT table_name FROM information_schema.tables "
                        "WHERE table_schema = :schema AND table_name = 'streaming_providers'"
                    ),
                    {"schema": schema},
                )
                .scalars()
                .all()
            )
            types = (
                conn.execute(
                    text(
                        "SELECT t.typname FROM pg_type t JOIN pg_namespace n ON n.oid = t.typnamespace "
                        "WHERE n.nspname = :schema AND t.typname = 'watchplace'"
                    ),
                    {"schema": schema},
                )
                .scalars()
                .all()
            )
        assert "place" not in columns
        assert tables == []
        assert types == []

        _alembic(schema, "upgrade", _AFTER)
        with engine.connect() as conn:
            assert conn.execute(text("SELECT count(*) FROM episode_watches")).scalar_one() == 1
        engine.dispose()
    finally:
        with admin.begin() as conn:
            conn.execute(text(f'DROP SCHEMA IF EXISTS "{schema}" CASCADE'))
        admin.dispose()
