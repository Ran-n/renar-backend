#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 00:49:54.283862
Revised: 2026/12/15 08:02:50.640960

Postgres time limits on the request handlers' transactions (database.py, main.py): the
request sessions carry them and the background ones don't, the limits end with the
transaction, a statement past the limit and a transaction idle past its limit each
answer 503 with an ERROR naming the route, and any other OperationalError is left to
the other handlers.
"""

import logging
import time

import pytest
from fastapi import Depends, FastAPI
from fastapi.testclient import TestClient
from sqlalchemy import text
from sqlalchemy.exc import OperationalError
from sqlalchemy.orm import Session

from renar_backend import main
from renar_backend.config import settings
from renar_backend.constants import SERVER_BUSY
from renar_backend.database import RequestSessionLocal, SessionLocal, engine, get_db


def _show(db: Session, name: str) -> str:
    return db.execute(text(f"SHOW {name}")).scalar_one()


def test_request_sessions_carry_both_limits():
    with RequestSessionLocal() as db:
        assert _show(db, "statement_timeout") == f"{settings.db_statement_timeout_s}s"
        assert _show(db, "idle_in_transaction_session_timeout") == "10min"


def test_the_limits_return_after_a_commit():
    with RequestSessionLocal() as db:
        db.execute(text("SELECT 1"))
        db.commit()
        assert _show(db, "statement_timeout") == f"{settings.db_statement_timeout_s}s"


def test_background_sessions_have_no_limit():
    with SessionLocal() as db:
        assert _show(db, "statement_timeout") == "0"
        assert _show(db, "idle_in_transaction_session_timeout") == "0"


def test_a_pooled_connection_keeps_no_limit_after_a_request():
    with RequestSessionLocal() as db:
        db.execute(text("SELECT 1"))
    with engine.connect() as conn:
        assert conn.execute(text("SHOW statement_timeout")).scalar_one() == "0"


def test_the_app_routes_the_time_limit_error_to_its_handler():
    assert main.app.exception_handlers[OperationalError] is main._handle_time_limit


def _app_with(route):
    """A small app with main's handlers and one route on the real request sessions."""
    app = FastAPI()
    app.add_exception_handler(OperationalError, main._handle_time_limit)
    app.add_api_route("/slow", route)
    return TestClient(app, raise_server_exceptions=False)


def test_a_statement_past_the_limit_answers_503_and_logs(monkeypatch, caplog):
    monkeypatch.setattr(settings, "db_statement_timeout_s", 1)

    def slow(db: Session = Depends(get_db)):
        db.execute(text("SELECT pg_sleep(3)"))

    with caplog.at_level(logging.ERROR, logger=main.__name__):
        r = _app_with(slow).get("/slow")
    assert r.status_code == 503
    assert r.json() == {"detail": SERVER_BUSY}
    assert "GET /slow hit the statement time limit" in caplog.text


def test_a_transaction_idle_past_the_limit_answers_503(monkeypatch, caplog):
    monkeypatch.setattr(settings, "db_idle_transaction_timeout_s", 1)

    def idle(db: Session = Depends(get_db)):
        db.execute(text("SELECT 1"))
        time.sleep(2)  # a bug leaves the transaction open while doing something else
        db.execute(text("SELECT 1"))

    with caplog.at_level(logging.ERROR, logger=main.__name__):
        assert _app_with(idle).get("/slow").status_code == 503
    assert "GET /slow lost its database connection" in caplog.text
    engine.dispose()  # Postgres closed that connection


def test_any_other_operational_error_is_not_a_time_limit():
    app = FastAPI()
    app.add_exception_handler(OperationalError, main._handle_time_limit)

    def other_error():
        raise OperationalError("SELECT 1", {}, RuntimeError("could not serialize access"))

    app.add_api_route("/other", other_error)
    r = TestClient(app, raise_server_exceptions=False).get("/other")
    assert r.status_code == 500


@pytest.mark.parametrize("sqlstate", ["40P01", "40001"])
def test_a_deadlock_or_serialization_failure_answers_503_to_retry(sqlstate, caplog):
    """Regression: Postgres ending one of two transactions that waited on each other was a 500."""

    class _Orig(Exception):
        pass

    orig = _Orig("deadlock detected")
    orig.sqlstate = sqlstate
    app = FastAPI()
    app.add_exception_handler(OperationalError, main._handle_time_limit)

    def deadlocked():
        raise OperationalError("UPDATE titles", {}, orig)

    app.add_api_route("/deadlocked", deadlocked)
    with caplog.at_level(logging.WARNING, logger=main.__name__):
        r = TestClient(app, raise_server_exceptions=False).get("/deadlocked")
    assert (r.status_code, r.json()) == (503, {"detail": SERVER_BUSY})
    assert "GET /deadlocked lost a lock wait to another request" in caplog.text
