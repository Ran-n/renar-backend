#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 08:46:06.436300
Revised: 2026/12/01 10:28:45.472763

Migration 5a1c9e7d3b20 (item 58): the entries that exist when it runs get
exactly one dateless status row each, the trigger it adds records later
changes, and downgrade then upgrade again works. Runs the real alembic
history in child processes against a throwaway schema, with data inserted
between the steps.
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
_BEFORE = "c9630a089934"
_AFTER = "5a1c9e7d3b20"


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


def test_existing_entries_get_one_dateless_row_and_the_trigger_records_later_changes():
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
                insert(meta.tables["users"]).values(username="mig", email="mig@example.com", password_hash="x")
            ).inserted_primary_key
            title_id = conn.execute(
                insert(meta.tables["titles"]).values(media_type="film", title="Old Film", title_key="old film")
            ).inserted_primary_key
            conn.execute(
                insert(meta.tables["media_items"]).values(user_id=user_id[0], title_id=title_id[0], status="watching")
            )
        _alembic(schema, "upgrade", _AFTER)
        with engine.begin() as conn:
            rows = conn.execute(text("SELECT status::text, changed_at FROM status_changes")).all()
            assert [(row[0], row[1]) for row in rows] == [("watching", None)]
            conn.execute(text("UPDATE media_items SET status = 'dropped'"))
            later = conn.execute(
                text("SELECT status::text, changed_at IS NOT NULL FROM status_changes ORDER BY id")
            ).all()
            assert [tuple(row) for row in later] == [("watching", False), ("dropped", True)]
        engine.dispose()

        _alembic(schema, "downgrade", _BEFORE)
        _alembic(schema, "upgrade", _AFTER)
        engine = create_engine(_schema_url(schema))
        with engine.connect() as conn:
            assert conn.execute(text("SELECT count(*) FROM status_changes")).scalar_one() == 1
        engine.dispose()
    finally:
        with admin.begin() as conn:
            conn.execute(text(f'DROP SCHEMA IF EXISTS "{schema}" CASCADE'))
        admin.dispose()
