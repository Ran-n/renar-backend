#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 00:20:03.641051
Revised: 2026/12/14 03:00:18.552825

The request counters held in memory and written in batches (users/usage_counts.py): many
calls become one upsert, anonymous and signed-in keys stay apart, a failed write keeps
its hits for the next one and the oldest kept batch is dropped on the third failure in a
row, a deleted user's hits go to no one, the flusher writes on its own, and the app's
shutdown writes what is left.
"""

import logging

import anyio
import pytest
from conftest import register
from fastapi.testclient import TestClient
from sqlalchemy import event

from renar_backend.database import SessionLocal, engine
from renar_backend.main import app
from renar_backend.models import EndpointStat, RequestDay, User
from renar_backend.users import usage_counts


def _rows(path):
    with SessionLocal() as db:
        rows = db.query(EndpointStat).filter(EndpointStat.path == path)
        return sorted(((r.user_id, r.count) for r in rows), key=lambda row: (row[0] is not None, row[0] or 0))


def _days(user_id):
    with SessionLocal() as db:
        return [r.count for r in db.query(RequestDay).filter(RequestDay.user_id == user_id)]


def _a_user(client):
    register(client, "alice")
    with SessionLocal() as db:
        return db.query(User).filter(User.username == "alice").one().id


def test_fifty_calls_make_one_upsert_of_fifty():
    statements = []

    def note(conn, cursor, statement, *args):
        if "endpoint_stats" in statement and statement.lstrip().upper().startswith("INSERT"):
            statements.append(statement)

    for _ in range(50):
        usage_counts.count("GET", "/fifty", None)
    event.listen(engine, "before_cursor_execute", note)
    try:
        assert usage_counts.flush() == 50
    finally:
        event.remove(engine, "before_cursor_execute", note)
    assert len(statements) == 1
    assert _rows("/fifty") == [(None, 50)]


def test_a_second_flush_adds_to_the_row():
    usage_counts.count("GET", "/twice", None)
    usage_counts.flush()
    usage_counts.count("GET", "/twice", None)
    usage_counts.count("GET", "/twice", None)
    usage_counts.flush()
    assert _rows("/twice") == [(None, 3)]


def test_nothing_pending_writes_nothing():
    assert usage_counts.flush() == 0


def test_anonymous_and_signed_in_hits_stay_apart(client):
    user_id = _a_user(client)
    usage_counts._pending.take()  # the sign-up's own hits
    usage_counts.count("GET", "/apart", None)
    usage_counts.count("GET", "/apart", user_id)
    usage_counts.count("GET", "/apart", user_id)
    usage_counts.flush()
    assert _rows("/apart") == [(None, 1), (user_id, 2)]
    assert _days(user_id) == [2]


def test_a_deleted_users_hits_go_to_no_one_and_make_no_day_row():
    usage_counts.count("GET", "/gone", 424_242)
    usage_counts.count("GET", "/gone", None)
    usage_counts.flush()
    assert _rows("/gone") == [(None, 2)]
    assert _days(424_242) == []


def _failing_writes(monkeypatch, failures):
    real = usage_counts._write
    left = {"n": failures}

    def write(batch):
        if left["n"] > 0:
            left["n"] -= 1
            raise RuntimeError("database down")
        real(batch)

    monkeypatch.setattr(usage_counts, "_write", write)


def test_a_failed_write_keeps_the_hits_for_the_next_flush(monkeypatch, caplog):
    _failing_writes(monkeypatch, failures=1)
    usage_counts.count("GET", "/kept", None)
    usage_counts.count("GET", "/kept", None)
    with caplog.at_level(logging.ERROR):
        assert usage_counts.flush() == 0
    assert "writing the usage counters failed (2 hit(s))" in caplog.text
    usage_counts.count("GET", "/kept", None)
    assert usage_counts.flush() == 3
    assert _rows("/kept") == [(None, 3)]
    assert not usage_counts._kept


def test_the_third_failure_in_a_row_drops_the_oldest_batch(monkeypatch, caplog):
    _failing_writes(monkeypatch, failures=3)
    for n in (1, 2, 3):
        for _ in range(n):
            usage_counts.count("GET", "/dropped", None)
        with caplog.at_level(logging.ERROR):
            usage_counts.flush()
    assert "dropping the oldest batch (1 hit(s))" in caplog.text
    assert usage_counts.flush() == 5  # the second and third batches survive
    assert _rows("/dropped") == [(None, 5)]


def test_a_failed_shutdown_write_gets_one_more_try(monkeypatch, caplog):
    _failing_writes(monkeypatch, failures=2)  # the flusher's write fails, and the first shutdown try too
    usage_counts.count("GET", "/retry-at-exit", None)
    with caplog.at_level(logging.ERROR):
        assert usage_counts.flush() == 0
        assert usage_counts.flush_at_shutdown() == 1
    assert _rows("/retry-at-exit") == [(None, 1)]
    assert "lost at shutdown" not in caplog.text
    assert not usage_counts._kept


def test_hits_still_unwritten_at_shutdown_are_logged_as_lost(monkeypatch, caplog):
    _failing_writes(monkeypatch, failures=3)
    usage_counts.count("GET", "/lost-at-exit", None)
    usage_counts.count("GET", "/lost-at-exit", None)
    with caplog.at_level(logging.ERROR):
        assert usage_counts.flush_at_shutdown() == 0
    assert "2 hit(s) lost at shutdown" in caplog.text
    assert not usage_counts._kept
    assert _rows("/lost-at-exit") == []


def test_the_flusher_writes_on_its_own(monkeypatch):
    monkeypatch.setattr(usage_counts, "FLUSH_EVERY_S", 0.01)
    usage_counts.count("GET", "/by-flusher", None)

    async def run_briefly():
        with anyio.move_on_after(0.5):
            await usage_counts.run_flusher()

    anyio.run(run_briefly)
    assert _rows("/by-flusher") == [(None, 1)]


@pytest.mark.usefixtures("monkeypatch")
def test_the_apps_shutdown_writes_what_is_left():
    with TestClient(app):  # runs the lifespan: its shutdown flushes
        usage_counts.count("GET", "/at-shutdown", None)
    assert _rows("/at-shutdown") == [(None, 1)]
