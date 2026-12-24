#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 08:55:43.738485
Revised: 2026/12/24 23:17:45.482061

The sweep of what killed test runs left (renar_backend/_test_leftovers.py),
on the real database: a schema nobody owns goes, one a live run owns stays,
one whose owner was killed goes, other names stay, a sweep already running
makes a second one step aside; old Temp entries go, young and open ones stay.
"""

import os
import subprocess
import sys
import time
import uuid
from pathlib import Path

import pytest
from _waits import PATIENCE_S
from conftest import _PG_BASE_URL
from sqlalchemy import create_engine, text

from renar_backend import _test_leftovers as leftovers


def _name(kind: str = "renar_test") -> str:
    return f"{kind}_{uuid.uuid4().hex[:8]}"


def _exec(sql: str, **params) -> object:
    engine = create_engine(_PG_BASE_URL)
    try:
        with engine.begin() as conn:
            result = conn.execute(text(sql), params)
            return result.scalars().all() if result.returns_rows else None
    finally:
        engine.dispose()


def _create(schema: str) -> str:
    _exec(f'CREATE SCHEMA "{schema}"')
    return schema


def _exists(schema: str) -> bool:
    return bool(_exec("SELECT nspname FROM pg_namespace WHERE nspname = :n", n=schema))


_TURN_CLASS = 0x52454E54  # an advisory-lock namespace beside the ones in _test_leftovers.py


@pytest.fixture(autouse=True)
def _one_sweep_at_a_time():
    """Every sweep here clears the whole database, so one worker's would drop, or be blocked by, what a test of this
    file has just made in another. They take turns; closing the connection ends the turn."""
    engine = create_engine(_PG_BASE_URL)
    try:
        with engine.connect() as conn:
            conn.execute(text("SELECT pg_advisory_lock(:a, 0)"), {"a": _TURN_CLASS})
            yield
            conn.execute(text("SELECT pg_advisory_unlock(:a, 0)"), {"a": _TURN_CLASS})
    finally:
        engine.dispose()


@pytest.fixture
def made():
    """Schemas a test makes, dropped afterwards whatever happened."""
    names: list[str] = []
    yield names
    for schema in names:
        _exec(f'DROP SCHEMA IF EXISTS "{schema}" CASCADE')


def _owner(schema: str) -> subprocess.Popen:
    """Another process that owns ``schema``, as a test run would."""
    code = (
        "import sys, time; from renar_backend import _test_leftovers as t; "
        f"t.take({_PG_BASE_URL!r}, {schema!r}); print('held', flush=True); time.sleep(600)"
    )
    proc = subprocess.Popen([sys.executable, "-c", code], stdout=subprocess.PIPE, text=True)
    assert proc.stdout.readline().strip() == "held"
    return proc


def _stop(proc: subprocess.Popen) -> None:
    proc.kill()
    proc.wait()
    proc.stdout.close()


def test_a_schema_nobody_owns_goes(made):
    made.append(schema := _create(_name()))
    itest = _create(_name("renar_itest"))
    made.append(itest)
    dropped = leftovers.sweep_schemas(_PG_BASE_URL)
    assert {schema, itest} <= set(dropped) and not _exists(schema) and not _exists(itest)


def test_a_migration_schema_nobody_owns_goes(made):
    made.append(schema := _create(_name("renar_mig")))
    assert schema in leftovers.sweep_schemas(_PG_BASE_URL)
    assert not _exists(schema)


def test_a_migration_schema_held_by_owned_stays_until_the_block_ends(made):
    made.append(schema := _create(_name("renar_mig")))
    with leftovers.owned(_PG_BASE_URL, schema):
        assert schema not in leftovers.sweep_schemas(_PG_BASE_URL)
        assert _exists(schema)
    assert schema in leftovers.sweep_schemas(_PG_BASE_URL)
    assert not _exists(schema)


def test_a_schema_a_live_run_owns_stays(made):
    made.append(schema := _name())
    owner = _owner(schema)  # owned before it exists: a sweep of another test run can't take it
    try:
        _create(schema)
        assert schema not in leftovers.sweep_schemas(_PG_BASE_URL)
        assert _exists(schema)
    finally:
        _stop(owner)


def test_a_schema_whose_owner_was_killed_goes(made):
    made.append(schema := _create(_name()))
    _stop(_owner(schema))  # killed: Postgres lets go of its lock
    deadline = time.monotonic() + PATIENCE_S
    while _exists(schema) and time.monotonic() < deadline:
        leftovers.sweep_schemas(_PG_BASE_URL)
    assert not _exists(schema)


@pytest.mark.parametrize(
    "name", ["renar_test_xyz", "renar_mig_xyz", "renar_test_0123456789", "public_test_01234567", "renar_tests"]
)
def test_other_schemas_stay(made, name):
    made.append(_create(name))
    leftovers.sweep_schemas(_PG_BASE_URL)
    assert _exists(name)


def test_a_second_sweep_steps_aside(made):
    made.append(schema := _create(_name()))
    engine = create_engine(_PG_BASE_URL)
    try:
        with engine.connect() as conn:
            conn.execute(text("SELECT pg_advisory_lock(:a, 0)"), {"a": leftovers._SWEEP_CLASS})
            assert leftovers.sweep_schemas(_PG_BASE_URL) == []
            conn.execute(text("SELECT pg_advisory_unlock(:a, 0)"), {"a": leftovers._SWEEP_CLASS})
    finally:
        engine.dispose()
    assert _exists(schema)


def test_lock_keys_fit_postgres_and_kinds_differ():
    names = ("renar_test_ffffffff", "renar_itest_ffffffff", "renar_test_00000000", "renar_mig_ffffffff")
    keys = {leftovers.lock_key(n) for n in names}
    assert len(keys) == 4 and all(-(2**31) <= v < 2**31 for _, v in keys)
    with pytest.raises(ValueError):
        leftovers.lock_key("public")


def test_a_failing_database_is_logged_not_raised(caplog):
    assert leftovers.sweep_schemas("postgresql+psycopg://nobody:x@127.0.0.1:1/none?connect_timeout=1") == []
    assert "not swept" in caplog.text


# ---------- Temp ----------


def _age(path: Path, seconds: float) -> Path:
    then = time.time() - seconds
    os.utime(path, (then, then))
    return path


def test_old_temp_entries_go_and_young_ones_stay(tmp_path):
    old_dir = tmp_path / "renar-tests-old"
    (old_dir / "media").mkdir(parents=True)
    old_log = tmp_path / "renar-itest-old.log"
    old_log.write_text("x")
    young = tmp_path / "renar-tests-young"
    young.mkdir()
    other = tmp_path / "tmp-something"
    other.mkdir()
    for path in (old_dir, old_log, other):
        _age(path, 2 * leftovers.TEMP_MAX_AGE_SECONDS)

    removed = leftovers.sweep_temp(tmp_path)

    assert set(removed) == {old_dir, old_log}
    assert young.exists() and other.exists() and not old_dir.exists() and not old_log.exists()


@pytest.mark.skipif(sys.platform != "win32", reason="only Windows refuses to remove an open file")
def test_an_open_temp_entry_stays(tmp_path):
    log = tmp_path / "renar-itest-open.log"
    with log.open("w") as handle:
        handle.write("x")
        handle.flush()
        _age(log, 2 * leftovers.TEMP_MAX_AGE_SECONDS)
        assert leftovers.sweep_temp(tmp_path) == []
        assert log.exists()


def test_one_schema_that_wont_drop_doesnt_stop_the_rest(made, monkeypatch, caplog):
    made.append(stuck := _create(_name()))
    made.append(free := _create(_name()))
    real = leftovers._drop_if_free

    def drop(conn, schema):
        if schema == stuck:
            raise RuntimeError("still in use")
        return real(conn, schema)

    monkeypatch.setattr(leftovers, "_drop_if_free", drop)
    dropped = leftovers.sweep_schemas(_PG_BASE_URL)
    assert free in dropped and stuck not in dropped and _exists(stuck)
    assert f"couldn't drop leftover test schema {stuck}" in caplog.text


def test_a_temp_entry_that_wont_go_is_logged(tmp_path, monkeypatch, caplog):
    entry = tmp_path / "renar-itest-broken.log"
    entry.touch()
    _age(entry, 2 * leftovers.TEMP_MAX_AGE_SECONDS)

    def broken(path):
        raise OSError("disk says no")

    monkeypatch.setattr(leftovers, "_remove", broken)
    assert leftovers.sweep_temp(tmp_path) == []
    assert "couldn't remove leftover" in caplog.text
