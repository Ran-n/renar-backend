#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 10:40:00.000000
Revised: 2026/12/01 10:28:45.597420

Migration 78e8c2a94e02 (item 65): the cached credits (cast, a film's
directors) and the cached details' created_by become title_people rows; the
cast is capped at 20 and keeps TMDB's order; malformed entries contribute
nothing. Downgrade removes the tables and the enum, and upgrade again refills
them from the same cache. Runs the real alembic history in child processes
against a throwaway schema.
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
_BEFORE = "e57cc2892872"
_AFTER = "78e8c2a94e02"

CREDITS_PAGE = {
    "cast": [{"id": 1, "name": "Ana", "character": "Lead", "profile_path": "/a.jpg"}, "junk"]
    + [{"id": 100 + n, "name": f"Extra {n}", "character": f"Part {n}"} for n in range(25)],
    "crew": [{"id": 2, "name": "Dir", "job": "Director"}, {"id": 3, "name": "Ed", "job": "Editor"}],
}
SHOW_DETAILS = {"created_by": [{"id": 4, "name": "Cora"}, {"name": "no id"}]}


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


def _people(engine) -> list[tuple]:
    with engine.connect() as conn:
        rows = conn.execute(
            text(
                "SELECT tp.title_id, p.tmdb_id, tp.role::text, tp.position, tp.character "
                "FROM title_people tp JOIN people p ON p.id = tp.person_id ORDER BY 1, 3, 4"
            )
        ).all()
    return [tuple(row) for row in rows]


def test_cached_credits_and_creators_fill_people_and_round_trip():
    schema = f"renar_mig_{uuid.uuid4().hex[:8]}"
    admin = create_engine(_PG_BASE_URL)
    with admin.begin() as conn:
        conn.execute(text(f'CREATE SCHEMA "{schema}"'))
    try:
        _alembic(schema, "upgrade", _BEFORE)
        engine = create_engine(_schema_url(schema))
        meta = Base.metadata
        with engine.begin() as conn:
            film_id = conn.execute(
                insert(meta.tables["titles"]).values(media_type="film", title="Film", title_key="film")
            ).inserted_primary_key[0]
            show_id = conn.execute(
                insert(meta.tables["titles"]).values(media_type="tv_show", title="Show", title_key="show")
            ).inserted_primary_key[0]
            for title_id, kind, payload in (
                (film_id, "credits", CREDITS_PAGE),
                (show_id, "credits", {"cast": [{"id": 5, "name": "Solo", "character": "Host"}], "crew": []}),
                (show_id, "details", SHOW_DETAILS),
            ):
                conn.execute(
                    insert(meta.tables["tmdb_cache"]).values(
                        title_id=title_id,
                        kind=kind,
                        season=-1,
                        language="en",
                        payload=payload,
                        fetched_at=datetime.now(UTC),
                    )
                )
        _alembic(schema, "upgrade", _AFTER)
        people = _people(engine)
        film_rows = [row for row in people if row[0] == film_id]
        assert [row[1:] for row in film_rows if row[2] == "cast"][:2] == [
            (1, "cast", 0, "Lead"),
            (100, "cast", 1, "Part 0"),
        ]
        assert len([row for row in film_rows if row[2] == "cast"]) == 20  # capped; the junk entry is skipped
        assert [row[1:] for row in film_rows if row[2] == "director"] == [(2, "director", 0, None)]
        assert not [row for row in film_rows if row[1] == 3]  # the editor is crew, not stored
        show_rows = [row[1:] for row in people if row[0] == show_id]
        assert show_rows == [(5, "cast", 0, "Host"), (4, "creator", 0, None)]
        engine.dispose()

        _alembic(schema, "downgrade", _BEFORE)
        engine = create_engine(_schema_url(schema))
        with engine.connect() as conn:
            tables = (
                conn.execute(
                    text(
                        "SELECT table_name FROM information_schema.tables WHERE table_schema = :schema "
                        "AND table_name IN ('people', 'title_people')"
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
                        "WHERE n.nspname = :schema AND t.typname = 'personrole'"
                    ),
                    {"schema": schema},
                )
                .scalars()
                .all()
            )
        assert tables == []
        assert types == []

        _alembic(schema, "upgrade", _AFTER)
        assert _people(engine) == people
        engine.dispose()
    finally:
        with admin.begin() as conn:
            conn.execute(text(f'DROP SCHEMA IF EXISTS "{schema}" CASCADE'))
        admin.dispose()
