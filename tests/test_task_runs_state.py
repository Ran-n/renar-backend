#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 04:36:21.800251
Revised: 2026/12/14 04:36:21.800251

task_runs' fail-safe when its state can't be loaded. A failed load keeps the
last-known-good state; with none ever loaded, no task runs (a task the DB
disabled must not start because the DB could not be read), and the load is
retried once per FAILURE_TTL, not on every call.
"""

import logging
from types import SimpleNamespace

import pytest

from renar_backend import task_runs
from renar_backend.negative_cache import FAILURE_TTL
from renar_backend.task_runs import _TaskState


@pytest.fixture
def clock(monkeypatch):
    now = [1000.0]
    monkeypatch.setattr(task_runs, "time", SimpleNamespace(time=lambda: now[0]))
    return now


@pytest.fixture
def loads(monkeypatch):
    """Every _load_state call is counted; the caller sets `fail` or `state`."""
    calls = {"count": 0, "fail": False, "state": None}

    def _load():
        calls["count"] += 1
        if calls["fail"]:
            raise RuntimeError("database is down")
        return calls["state"]

    monkeypatch.setattr(task_runs, "_load_state", _load)
    return calls


def test_a_task_the_db_disabled_does_not_run_when_the_state_never_loaded(clock, loads, caplog):
    loads["fail"] = True

    with caplog.at_level(logging.ERROR, logger=task_runs._log.name):
        assert task_runs.is_enabled("episode_check") is False

    assert "could not load periodic task state" in caplog.text


def test_the_interval_of_a_task_with_no_state_is_its_default(clock, loads):
    loads["fail"] = True

    assert task_runs.get_interval_minutes("episode_check") == 360


def test_a_failed_load_keeps_the_last_known_good_state(clock, loads):
    loads["state"] = {"film_check": _TaskState(False, 360)}
    assert task_runs.is_enabled("film_check") is False

    clock[0] += 10  # the cache is stale now, so the next call reloads
    loads["fail"] = True

    assert task_runs.is_enabled("film_check") is False
    assert task_runs.is_enabled("episode_check") is True  # a key not in the state keeps its default


def test_a_failed_load_is_retried_once_per_failure_ttl(clock, loads):
    loads["fail"] = True

    task_runs.is_enabled("episode_check")
    task_runs.is_enabled("film_check")
    assert loads["count"] == 1

    clock[0] += FAILURE_TTL
    task_runs.is_enabled("episode_check")
    assert loads["count"] == 2

    loads["fail"] = False
    loads["state"] = {"episode_check": _TaskState(True, 360)}
    clock[0] += FAILURE_TTL
    assert task_runs.is_enabled("episode_check") is True
    assert loads["count"] == 3


def test_a_successful_load_enables_what_the_db_enabled(clock, loads):
    loads["state"] = {"episode_check": _TaskState(True, 60)}

    assert task_runs.is_enabled("episode_check") is True
    assert task_runs.get_interval_minutes("episode_check") == 60
