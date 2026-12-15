#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 11:22:02.252677
Revised: 2026/12/14 03:00:18.096309

Shared fixtures for migration tests that run the real alembic history in a child process
against a throwaway schema of the test server (the pattern the older test_migration_*.py
files each still spell out).
"""

import contextlib
import os
import subprocess
import sys
import uuid
from collections.abc import Iterator
from pathlib import Path

from conftest import _PG_BASE_URL
from sqlalchemy import Engine, create_engine, text

from renar_backend import _test_leftovers

_ROOT = Path(__file__).resolve().parent.parent


def schema_url(schema: str) -> str:
    return f"{_PG_BASE_URL}?options=-csearch_path%3D{schema}"


def alembic(schema: str, *args: str) -> None:
    """Run `alembic <args>` on the schema; a failure fails the test with alembic's own error."""
    result = subprocess.run(  # fixed argv, no shell
        [sys.executable, "-m", "alembic", *args],
        cwd=_ROOT,
        env={**os.environ, "DATABASE_URL": schema_url(schema)},
        capture_output=True,
        text=True,
        timeout=600,
        check=False,
    )
    assert result.returncode == 0, f"alembic {' '.join(args)} failed:\n{result.stderr[-4000:]}"


@contextlib.contextmanager
def throwaway_schema() -> Iterator[tuple[str, Engine]]:
    """A new empty schema and an engine bound to it; both are dropped afterwards."""
    schema = f"renar_mig_{uuid.uuid4().hex[:8]}"
    with _test_leftovers.owned(_PG_BASE_URL, schema):  # owned before it exists: a sweep can't take it
        admin = create_engine(_PG_BASE_URL)
        with admin.begin() as conn:
            conn.execute(text(f'CREATE SCHEMA "{schema}"'))
        engine = create_engine(schema_url(schema))
        try:
            yield schema, engine
        finally:
            engine.dispose()
            with admin.begin() as conn:
                conn.execute(text(f'DROP SCHEMA IF EXISTS "{schema}" CASCADE'))
            admin.dispose()
