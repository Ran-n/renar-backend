#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/29 02:38:03.357359
Revised: 2026/12/01 10:28:45.216291

The ownership check before every migration (alembic/preflight.py).

0.25.0's migration failed on prod with "must be owner of function
trg_media_items_watch_minutes": 8 functions and 2 enum types were still owned
by ``postgres``. The check must find every kind of object a migration may
change, offer the statements that fix them, and make alembic stop before it
migrates anything.

The test role can't create other roles, so "someone else's objects" is played
two ways: asking about an owner that owns nothing (every object in the
suite's schema is then foreign), and pointing alembic at ``pg_catalog``,
which the bootstrap superuser owns.
"""

import importlib.util
import os
import subprocess
import sys
from pathlib import Path

import pytest
from conftest import _PG_BASE_URL
from sqlalchemy import create_engine, text

from renar_backend.database import engine

pytestmark = pytest.mark.regression

_ROOT = Path(__file__).resolve().parent.parent


def _preflight():
    spec = importlib.util.spec_from_file_location("preflight_under_test", _ROOT / "alembic" / "preflight.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


preflight = _preflight()


def test_objects_of_another_owner_are_all_found():
    with engine.connect() as conn:
        found = preflight.foreign_objects(conn, "nobody-owns-this")
    kinds = {kind for kind, _, _ in found}
    names = " ".join(name for _, name, _ in found)
    assert {"TABLE", "FUNCTION", "TYPE"} <= kinds
    assert "trg_media_items_watch_minutes()" in names  # the function 0.25.0 tripped on
    assert ".mediatype" in names and ".watchstatus" in names  # the two enums it left behind


def test_identity_sequences_follow_their_table():
    """ALTER SEQUENCE ... OWNER refuses a sequence linked to a table; the
    table's own ALTER moves it, so it isn't listed."""
    with engine.connect() as conn:
        found = preflight.foreign_objects(conn, "nobody-owns-this")
    assert [name for kind, name, _ in found if kind == "SEQUENCE"] == []


def test_the_migrating_role_owns_everything_it_built():
    with engine.connect() as conn:
        preflight.check(conn)  # no OwnershipError


def test_the_fix_names_each_object_and_the_role():
    objects = [("FUNCTION", "public.f()", "postgres"), ("TYPE", "public.mediatype", "postgres")]
    assert preflight.fix_statements(objects, "renar") == [
        'ALTER FUNCTION public.f() OWNER TO "renar";',
        'ALTER TYPE public.mediatype OWNER TO "renar";',
    ]


def test_other_databases_are_not_checked():
    sqlite = create_engine("sqlite://")
    with sqlite.connect() as conn:
        preflight.check(conn)
    sqlite.dispose()


def test_alembic_stops_before_migrating_when_it_owns_too_little():
    """The real wiring: env.py runs the check first. pg_catalog belongs to
    the bootstrap superuser, so alembic must refuse and say how to fix it."""
    result = subprocess.run(  # noqa: S603 (fixed argv, no shell)
        [sys.executable, "-m", "alembic", "upgrade", "head"],
        cwd=_ROOT,
        env={**os.environ, "DATABASE_URL": f"{_PG_BASE_URL}?options=-csearch_path%3Dpg_catalog"},
        capture_output=True,
        text=True,
        encoding="utf-8",
        timeout=300,
        check=False,
    )
    assert result.returncode != 0
    assert "OwnershipError" in result.stderr and "Nothing was migrated" in result.stderr
    assert 'OWNER TO "reska";' in result.stderr


def test_the_deploy_tool_s_form_of_the_query_runs_as_is():
    """deploy-prod sends the query through psql with ``current_user`` in
    place of the bind parameter."""
    with engine.connect() as conn:
        assert conn.execute(text(preflight.FOREIGN_OBJECTS_SQL.format(owner="current_user"))).all() == []
