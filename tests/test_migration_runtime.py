#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 09:38:59.437262
Revised: 2026/12/01 10:28:45.320277

Migration e3a7c5b2d9f4 (item 62): the episodes that exist when it runs get the
runtime their cached TMDB season page gives, when that is positive; a page
without an episodes list, an episode without a runtime and a zero runtime all
stay empty. Downgrade drops the column and upgrade again refills it from the
same cache. Runs the real alembic history in child processes against a
throwaway schema.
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

from renar_backend.database import Base

pytestmark = pytest.mark.regression

_ROOT = Path(__file__).resolve().parent.parent
_BEFORE = "d4f1a8c3e9b2"
_AFTER = "e3a7c5b2d9f4"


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


def _season_page(episodes: object) -> dict:
    return {"episodes": episodes}


def test_cached_season_pages_fill_runtimes_and_downgrade_then_upgrade_refills():
    schema = f"renar_mig_{uuid.uuid4().hex[:8]}"
    admin = create_engine(_PG_BASE_URL)
    with admin.begin() as conn:
        conn.execute(text(f'CREATE SCHEMA "{schema}"'))
    try:
        _alembic(schema, "upgrade", _BEFORE)
        engine = create_engine(_schema_url(schema))
        meta = Base.metadata
        with engine.begin() as conn:
            show_id = conn.execute(
                insert(meta.tables["titles"]).values(media_type="tv_show", title="Old Show", title_key="old show")
            ).inserted_primary_key[0]
            bare_id = conn.execute(
                insert(meta.tables["titles"]).values(media_type="tv_show", title="Bare", title_key="bare")
            ).inserted_primary_key[0]
            for number in (1, 2, 3, 4):
                conn.execute(insert(meta.tables["episodes"]).values(title_id=show_id, season=1, episode_number=number))
            conn.execute(insert(meta.tables["episodes"]).values(title_id=bare_id, season=1, episode_number=1))
            pages = [
                (
                    show_id,
                    _season_page([
                        {"episode_number": 1, "runtime": 42},
                        {"episode_number": 2, "runtime": None},
                        {"episode_number": 3, "runtime": 0},
                        {"episode_number": 4, "runtime": 44.6},
                    ]),
                ),
                (bare_id, {"name": "no episodes list"}),
            ]
            for title_id, payload in pages:
                conn.execute(
                    insert(meta.tables["tmdb_cache"]).values(
                        title_id=title_id,
                        kind="season",
                        season=1,
                        language="en",
                        payload=payload,
                        fetched_at=datetime.now(UTC),
                    )
                )
        _alembic(schema, "upgrade", _AFTER)
        with engine.connect() as conn:
            stored = conn.execute(
                text("SELECT title_id, episode_number, runtime_minutes FROM episodes ORDER BY title_id, episode_number")
            ).all()
        by_title: dict[int, list[tuple[int, int | None]]] = {}
        for title_id, number, runtime in stored:
            by_title.setdefault(title_id, []).append((number, runtime))
        assert by_title[show_id] == [(1, 42), (2, None), (3, None), (4, 45)]
        assert by_title[bare_id] == [(1, None)]
        engine.dispose()

        _alembic(schema, "downgrade", _BEFORE)
        engine = create_engine(_schema_url(schema))
        with engine.connect() as conn:
            columns = (
                conn.execute(
                    text(
                        "SELECT column_name FROM information_schema.columns "
                        "WHERE table_schema = :schema AND table_name = 'episodes'"
                    ),
                    {"schema": schema},
                )
                .scalars()
                .all()
            )
        assert "runtime_minutes" not in columns
        _alembic(schema, "upgrade", _AFTER)
        with engine.connect() as conn:
            refilled = (
                conn.execute(
                    text("SELECT runtime_minutes FROM episodes WHERE title_id = :t ORDER BY episode_number"),
                    {"t": show_id},
                )
                .scalars()
                .all()
            )
        assert refilled == [42, None, None, 45]
        engine.dispose()
    finally:
        with admin.begin() as conn:
            conn.execute(text(f'DROP SCHEMA IF EXISTS "{schema}" CASCADE'))
        admin.dispose()
