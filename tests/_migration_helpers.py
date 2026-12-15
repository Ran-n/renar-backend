#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/07 15:33:59.309674
Revised: 2026/12/14 03:00:18.156761

What the migration tests share: running Alembic against a schema of its own,
and ``scratch``, a fixture giving each test an empty schema (dropped after)
with small helpers to seed rows and read the result.
"""

import os
import subprocess
import sys
import uuid
from pathlib import Path

import pytest
from conftest import _PG_BASE_URL
from sqlalchemy import column, create_engine, insert, text
from sqlalchemy import table as sa_table
from sqlalchemy.engine import Engine

from renar_backend import _test_leftovers
from renar_backend.database import Base

ROOT = Path(__file__).resolve().parent.parent


def schema_url(schema: str) -> str:
    return f"{_PG_BASE_URL}?options=-csearch_path%3D{schema}"


def alembic(schema: str, *args: str) -> None:
    result = subprocess.run(  # fixed argv, no shell
        [sys.executable, "-m", "alembic", *args],
        cwd=ROOT,
        env={**os.environ, "DATABASE_URL": schema_url(schema)},
        capture_output=True,
        text=True,
        timeout=600,
        check=False,
    )
    assert result.returncode == 0, f"alembic {' '.join(args)} failed:\n{result.stderr[-4000:]}"


class ScratchSchema:
    """An empty schema to migrate up and down, seed and read."""

    def __init__(self, name: str):
        self.name = name
        self.engine: Engine = create_engine(schema_url(name))

    def migrate(self, direction: str, revision: str) -> None:
        """Run Alembic, then drop pooled connections: their prepared statements predate the change."""
        alembic(self.name, direction, revision)
        self.engine.dispose()

    def insert(self, table: str, **values) -> int:
        """One row through today's table definition (only the given columns); its key."""
        with self.engine.begin() as conn:
            return conn.execute(insert(Base.metadata.tables[table]).values(**values)).inserted_primary_key[0]

    def insert_old(self, table: str, **values) -> int:
        """One row with only the given columns and no model defaults, for a
        revision older than today's models; its ``id``."""
        columns = [column(name) for name in values]
        statement = insert(sa_table(table, *columns, column("id"))).values(**values).returning(column("id"))
        with self.engine.begin() as conn:
            return conn.execute(statement).scalar_one()

    def execute(self, *statements: str) -> None:
        """Run the statements in one transaction."""
        with self.engine.begin() as conn:
            for statement in statements:
                conn.execute(text(statement))

    def rows(self, sql: str, **params) -> list[tuple]:
        with self.engine.connect() as conn:
            return [tuple(row) for row in conn.execute(text(sql), params)]

    def scalars(self, sql: str, **params) -> list:
        with self.engine.connect() as conn:
            return list(conn.execute(text(sql), params).scalars())

    def columns(self, table: str) -> list[str]:
        return self.scalars(
            "SELECT column_name FROM information_schema.columns WHERE table_schema = :schema AND table_name = :table",
            schema=self.name,
            table=table,
        )

    def has_table(self, table: str) -> bool:
        sql = "SELECT 1 FROM information_schema.tables WHERE table_schema = :schema AND table_name = :table"
        return bool(self.scalars(sql, schema=self.name, table=table))

    def has_type(self, type_name: str) -> bool:
        sql = (
            "SELECT 1 FROM pg_type t JOIN pg_namespace n ON n.oid = t.typnamespace "
            "WHERE n.nspname = :schema AND t.typname = :type_name"
        )
        return bool(self.scalars(sql, schema=self.name, type_name=type_name))


@pytest.fixture
def scratch():
    """A ``ScratchSchema`` of its own, dropped with everything in it after the test."""
    name = f"renar_mig_{uuid.uuid4().hex[:8]}"
    with _test_leftovers.owned(_PG_BASE_URL, name):  # owned before it exists: a sweep can't take it
        admin = create_engine(_PG_BASE_URL)
        with admin.begin() as conn:
            conn.execute(text(f'CREATE SCHEMA "{name}"'))
        schema = ScratchSchema(name)
        try:
            yield schema
        finally:
            schema.engine.dispose()
            with admin.begin() as conn:
                conn.execute(text(f'DROP SCHEMA IF EXISTS "{name}" CASCADE'))
            admin.dispose()
