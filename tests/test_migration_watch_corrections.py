#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 09:40:50.687664
Revised: 2026/12/01 10:28:45.660582
"""

import os
import subprocess
import sys
import uuid
from pathlib import Path

import pytest
from conftest import _PG_BASE_URL
from sqlalchemy import create_engine, insert, text

from renar_backend.database import Base

pytestmark = pytest.mark.regression

_ROOT = Path(__file__).resolve().parent.parent
_BEFORE = "e3a7c5b2d9f4"
_AFTER = "bdf88cc997c5"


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


def _total(engine) -> int:
    with engine.connect() as conn:
        return conn.execute(text("SELECT total_watch_minutes FROM users")).scalar_one()


def test_corrections_are_installed_recomputed_and_removed_by_the_migration_pair():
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
                insert(meta.tables["users"]).values(username="corr", email="corr@example.com", password_hash="x")
            ).inserted_primary_key[0]
            title_id = conn.execute(
                insert(meta.tables["titles"]).values(
                    media_type="tv_show", title="Corr", title_key="corr", runtime_minutes=50, total_episodes=2
                )
            ).inserted_primary_key[0]
            conn.execute(
                insert(meta.tables["episodes"]).values(
                    title_id=title_id, season=1, episode_number=1, runtime_minutes=60
                )
            )
            conn.execute(insert(meta.tables["episodes"]).values(title_id=title_id, season=1, episode_number=2))
            item_id = conn.execute(
                insert(meta.tables["media_items"]).values(
                    user_id=user_id, title_id=title_id, status="watching", episodes_watched=2
                )
            ).inserted_primary_key[0]
            conn.execute(
                insert(meta.tables["episode_watches"]),
                [
                    {"media_item_id": item_id, "season": 1, "episode": 1},
                    {"media_item_id": item_id, "season": 1, "episode": 2},
                ],
            )
        assert _total(engine) == 2 * 50  # base before the migration: both episodes at the show's runtime

        _alembic(schema, "upgrade", _AFTER)
        assert _total(engine) == 2 * 50 + (60 - 50)  # recomputed with the own runtime of episode 1

        with engine.begin() as conn:
            conn.execute(text("UPDATE episodes SET runtime_minutes = 70 WHERE episode_number = 1"))
        assert _total(engine) == 2 * 50 + (70 - 50)  # the trigger follows a runtime change

        _alembic(schema, "downgrade", _BEFORE)
        assert _total(engine) == 2 * 50  # downgrade recomputes the base only
        with engine.connect() as conn:
            left = conn.execute(
                text(
                    "SELECT count(*) FROM pg_proc p JOIN pg_namespace n ON n.oid = p.pronamespace "
                    "WHERE n.nspname = :schema AND p.proname IN "
                    "('_watch_correction', '_row_correction', '_item_corrections', 'trg_episodes_correction')"
                ),
                {"schema": schema},
            ).scalar_one()
        assert left == 0

        _alembic(schema, "upgrade", _AFTER)
        assert _total(engine) == 2 * 50 + (70 - 50)
        engine.dispose()
    finally:
        with admin.begin() as conn:
            conn.execute(text(f'DROP SCHEMA IF EXISTS "{schema}" CASCADE'))
        admin.dispose()
