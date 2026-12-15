#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 03:01:03.606795
Revised: 2026/12/14 03:43:42.816204

What the legal-notice run leaves for the admin page: a run that was busy, and a
run that crashed, are both recorded as the last outcome, not silently dropped
(src/renar_backend/legal_notices.py)."""

import logging

import pytest

from renar_backend import legal_notices
from renar_backend.database import SessionLocal

pytestmark = pytest.mark.regression


@pytest.fixture(autouse=True)
def _no_outcome_before(monkeypatch):
    monkeypatch.setattr(legal_notices, "last_outcome", None)


def test_a_run_that_finds_another_running_is_logged_and_shown(caplog):
    """Regression: the busy outcome was returned and then dropped, so the page
    kept showing the previous run as if nothing had happened."""
    assert legal_notices._running.acquire(blocking=False)
    try:
        with caplog.at_level(logging.WARNING, logger="renar_backend"), SessionLocal() as db:
            outcome = legal_notices.send_all(db)
    finally:
        legal_notices._running.release()
    assert outcome.errors == ["a send is already running"]
    assert legal_notices.last_outcome is outcome
    assert "a send is already running" in caplog.text


def test_a_crashed_run_is_recorded_and_raised_again(monkeypatch, caplog):
    def crash(db, today, outcome):
        raise RuntimeError("the database went away")

    monkeypatch.setattr(legal_notices, "_record_all", crash)
    with (
        caplog.at_level(logging.ERROR, logger="renar_backend"),
        SessionLocal() as db,
        pytest.raises(RuntimeError),
    ):
        legal_notices.send_all(db)

    outcome = legal_notices.last_outcome
    assert outcome is not None
    assert outcome.errors == ["the run failed (RuntimeError); see the server log"]
    assert "legal notices: the run failed (RuntimeError)" in caplog.text
    assert legal_notices._running.acquire(blocking=False)  # the crash didn't hold the lock
    legal_notices._running.release()
