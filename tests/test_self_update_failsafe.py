#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 04:36:21.962867
Revised: 2026/12/15 15:37:44.936730

self_update.py when something other than a StepFailed goes wrong: an
unexpected error in the middle of the swap must roll back exactly like a
failed step, and a lock file that can't be renewed is logged without failing
the step that was running.
"""

import logging
import sys

import pytest

from renar_backend import self_update
from renar_backend.self_update import Updater


@pytest.fixture
def updater(tmp_path) -> Updater:
    repo = tmp_path / "repo"
    (repo / "logs").mkdir(parents=True)
    stage = tmp_path / "stage"
    (stage / self_update.CODE_DIR / "renar_backend").mkdir(parents=True)
    (stage / self_update.CODE_DIR / "renar_backend" / "__init__.py").write_text("", encoding="utf-8")
    args = self_update.parse_args([
        "--repo", str(repo), "--uv", "uv", "--mode", "tarball", "--stage", str(stage),
        "--from-version", "0.1.0", "--to-version", "0.2.0",
        "--base-url", "http://127.0.0.1:1", "--log-path", str(repo / "logs" / "u.log"),
    ])  # fmt: skip
    return Updater(args, repo / "logs" / "u.log")


def _denied(*args, **kwargs):
    raise PermissionError(13, "Access is denied")


def test_a_lock_that_cannot_be_renewed_is_logged_not_raised(updater, monkeypatch, caplog):
    """Regression: renew_lock caught only FileNotFoundError, so a PermissionError
    escaped run() and, from there, the update."""
    monkeypatch.setattr(self_update.os, "utime", _denied)

    with caplog.at_level(logging.ERROR, logger=self_update._log.name):
        updater.renew_lock()

    assert "could not renew the lock" in caplog.text


def test_a_step_still_runs_when_its_lock_cannot_be_renewed(updater, monkeypatch):
    monkeypatch.setattr(self_update.os, "utime", _denied)
    cmd = [sys.executable, "-c", "print('step ran')"]

    assert "step ran" in updater.run(cmd, "sync")


def test_the_lock_is_freed_when_the_helper_cannot_open_its_log(tmp_path):
    """Regression: the log file was opened before the try, so a log that couldn't be
    opened left the lock held until it went stale (15 minutes)."""
    repo = tmp_path / "repo"
    (repo / "logs").mkdir(parents=True)
    lock = repo / "logs" / self_update.LOCK_FILE
    lock.write_text("{}", encoding="utf-8")
    log_path = repo / "logs" / "u.log"
    log_path.mkdir()  # a directory can't be opened as the log file
    argv = [
        "--repo", str(repo), "--uv", "uv", "--mode", "tarball", "--stage", str(tmp_path),
        "--from-version", "0.1.0", "--to-version", "0.2.0",
        "--base-url", "http://127.0.0.1:1", "--log-path", str(log_path),
    ]  # fmt: skip

    with pytest.raises(OSError):
        self_update.main(argv)

    assert not lock.exists()
