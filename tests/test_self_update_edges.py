#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/13 15:35:11.786086
Revised: 2026/12/14 18:43:18.003232

self_update.py's failure handling, piece by piece on throwaway trees: file
moves and restores that fail half way, a release adding a file the old one
didn't have, steps whose command can't even start, a lost lock file, an
unwritable reload marker, health probes that never see the new worker, and
a crash outside any step still ending in a status file.
"""

import http.client
import json
import logging
import os
import shutil
import subprocess
import sys
import time
import urllib.error
from pathlib import Path
from types import SimpleNamespace

import pytest

from renar_backend import self_update, update_check
from renar_backend.self_update import GitRefs, GitSource, StepFailed, TarballSource, Updater


def _release(stage: Path) -> Path:
    pkg = stage / self_update.CODE_DIR / "renar_backend"
    pkg.mkdir(parents=True)
    (pkg / "__init__.py").write_text("", encoding="utf-8")
    return stage


def _tarball(tmp_path: Path) -> TarballSource:
    repo = tmp_path / "repo"
    repo.mkdir()
    return TarballSource(repo, _release(tmp_path / "stage"))


def _deny(monkeypatch, name: str, fail_on):
    real = getattr(shutil if name == "rmtree" else os, name)

    def _maybe(*args, **kwargs):
        if fail_on(*args):
            raise PermissionError(13, "Access is denied")
        return real(*args, **kwargs)

    monkeypatch.setattr(shutil if name == "rmtree" else os, name, _maybe)


# ---------------------------------------------------------------------------
# _remove / GitSource
# ---------------------------------------------------------------------------


def test_remove_ignores_a_path_that_is_already_gone(tmp_path):
    self_update._remove(tmp_path / "never-existed")


def test_git_stage_with_nothing_to_check_out(tmp_path):
    calls = []

    answers = {"rev-parse": "a" * 40 + "\n", "status": "", "ls-tree": "\n"}  # ls-tree lists none of the staged paths

    def _run(cmd, step):
        calls.append(cmd[1])
        return answers[cmd[1]]

    GitSource(tmp_path, _run, GitRefs("git", "a" * 40, "b" * 40)).stage()

    assert calls == ["rev-parse", "status", "ls-tree"]


# ---------------------------------------------------------------------------
# TarballSource
# ---------------------------------------------------------------------------


def test_begin_fails_when_the_old_backup_cannot_be_cleared(tmp_path, monkeypatch):
    source = _tarball(tmp_path)
    source.previous.mkdir(parents=True)
    _deny(monkeypatch, "rmtree", lambda path, *a: Path(path) == source.previous)

    with pytest.raises(StepFailed) as exc:
        source.begin()

    assert exc.value.step == "begin"
    assert "can't reset" in exc.value.detail


def test_a_file_new_in_this_release_is_installed_then_removed_on_rollback(tmp_path):
    source = _tarball(tmp_path)
    (source.stage_dir / "NEW_FILE.txt").write_text("new", encoding="utf-8")
    source.begin()

    source.move_in("NEW_FILE.txt", "stage")
    assert (source.repo / "NEW_FILE.txt").read_text(encoding="utf-8") == "new"
    assert source.moved == [("NEW_FILE.txt", False)]

    source.restore()
    assert not (source.repo / "NEW_FILE.txt").exists()
    assert source.moved == []


def test_move_in_failure_is_a_failed_step(tmp_path, monkeypatch, caplog):
    source = _tarball(tmp_path)
    (source.stage_dir / "uv.lock").write_text("lock", encoding="utf-8")
    source.begin()
    _deny(monkeypatch, "replace", lambda src, dst: Path(dst) == source.repo / "uv.lock")

    with pytest.raises(StepFailed) as exc:
        source.move_in("uv.lock", "stage")

    assert exc.value.step == "stage"
    assert "could not move uv.lock into place" in caplog.text


def test_restore_failure_is_a_failed_rollback(tmp_path, monkeypatch, caplog):
    source = _tarball(tmp_path)
    (source.repo / "uv.lock").write_text("old", encoding="utf-8")
    (source.stage_dir / "uv.lock").write_text("new", encoding="utf-8")
    source.begin()
    source.move_in("uv.lock", "stage")
    _deny(monkeypatch, "replace", lambda src, dst: Path(src) == source.previous / "uv.lock")

    with pytest.raises(StepFailed) as exc:
        source.restore()

    assert exc.value.step == "rollback-restore"
    assert "could not restore uv.lock" in caplog.text


def test_finish_logs_when_the_stage_cannot_be_removed(tmp_path, monkeypatch, caplog):
    source = _tarball(tmp_path)
    _deny(monkeypatch, "rmtree", lambda path, *a: Path(path) == source.stage_dir)

    source.finish()

    assert "could not remove" in caplog.text
    assert source.stage_dir.exists()


# ---------------------------------------------------------------------------
# Updater plumbing
# ---------------------------------------------------------------------------


@pytest.fixture
def updater(tmp_path) -> Updater:
    repo = tmp_path / "repo"
    (repo / "logs").mkdir(parents=True)
    (repo / self_update.CODE_DIR / "renar_backend").mkdir(parents=True)
    (repo / self_update.CODE_DIR / "renar_backend" / "__init__.py").write_text("", encoding="utf-8")
    stage = _release(tmp_path / "stage")
    args = self_update.parse_args([
        "--repo", str(repo), "--uv", "uv", "--mode", "tarball", "--stage", str(stage),
        "--from-version", "0.1.0", "--to-version", "0.2.0",
        "--base-url", "http://127.0.0.1:1", "--log-path", str(repo / "logs" / "u.log"),
        "--health-timeout", "0.5",
    ])  # fmt: skip
    return Updater(args, repo / "logs" / "u.log")


@pytest.mark.parametrize("error", [FileNotFoundError("uv"), subprocess.TimeoutExpired("uv", 600)])
def test_a_command_that_cannot_run_is_a_failed_step(updater, monkeypatch, error):
    def _boom(*args, **kwargs):
        raise error

    monkeypatch.setattr(self_update.subprocess, "Popen", _boom)

    with pytest.raises(StepFailed) as exc:
        updater.run(["uv", "sync"], "sync")

    assert exc.value.step == "sync"


_PARENT = """\
import subprocess, sys
subprocess.Popen([sys.executable, "-c", "import time, pathlib; time.sleep(3); pathlib.Path(sys.argv[1]).touch()"
                  .replace("pathlib;", "pathlib, sys;"), sys.argv[1]]).wait()
"""


def test_a_step_that_times_out_takes_its_children_with_it(updater, monkeypatch, tmp_path):
    """The migration that `uv run` started must not finish after the rollback."""
    done = tmp_path / "grandchild-finished"
    script = tmp_path / "parent.py"
    script.write_text(_PARENT, encoding="utf-8")
    monkeypatch.setattr(self_update, "STEP_TIMEOUT_SECONDS", 1.5)

    with pytest.raises(StepFailed) as exc:
        updater.run([sys.executable, str(script), str(done)], "migrate")

    assert "timed out" in exc.value.detail
    time.sleep(3)
    assert not done.exists()


@pytest.mark.parametrize("name", ["nt", "posix"])
def test_kill_tree_per_platform(monkeypatch, name):
    calls = []
    monkeypatch.setattr(self_update, "os", SimpleNamespace(name=name, killpg=lambda *a: calls.append(a)))
    monkeypatch.setattr(self_update, "signal", SimpleNamespace(SIGKILL=9))
    monkeypatch.setattr(self_update.subprocess, "run", lambda cmd, **kw: calls.append(tuple(cmd)))

    self_update._kill_tree(SimpleNamespace(pid=77))

    assert calls == [("taskkill", "/F", "/T", "/PID", "77") if name == "nt" else (77, 9)]


def test_every_step_renews_the_lock(updater, monkeypatch):
    lock = updater.logs / self_update.LOCK_FILE
    lock.write_text("{}", encoding="utf-8")
    os.utime(lock, (1, 1))
    updater.run([sys.executable, "-c", ""], "sync")
    assert time.time() - lock.stat().st_mtime < 60

    os.utime(lock, (1, 1))
    monkeypatch.setattr(self_update.urllib.request, "urlopen", lambda *a, **kw: _Response({"version": "0.2.0"}))
    monkeypatch.setattr(updater, "_worker_started_at", lambda: 1.0)
    updater.wait_healthy("0.2.0", 0.0, "verify")
    assert time.time() - lock.stat().st_mtime < 60


def test_a_step_is_shorter_than_the_lock():
    assert self_update.STEP_TIMEOUT_SECONDS + self_update.KILL_TIMEOUT_SECONDS < update_check.STALE_LOCK_SECONDS


def test_renewing_a_missing_lock_is_logged(updater, caplog):
    with caplog.at_level(logging.WARNING, logger=self_update.__name__):
        updater.renew_lock()

    assert "nothing stops a second update" in caplog.text


def test_release_lock_tolerates_a_missing_lock(updater, caplog):
    with caplog.at_level(logging.WARNING, logger=self_update.__name__):
        updater.release_lock()

    assert "lock file already gone" in caplog.text


def test_touch_reload_failure_is_a_failed_step(updater, monkeypatch):
    def _denied(path, times):
        raise PermissionError(13, "Access is denied")

    monkeypatch.setattr(self_update.os, "utime", _denied)

    with pytest.raises(StepFailed) as exc:
        updater.touch_reload("swap")

    assert exc.value.step == "swap"


def test_current_revision_none_on_an_unstamped_database(updater, monkeypatch):
    monkeypatch.setattr(updater, "run", lambda cmd, step: "INFO  [alembic.runtime] Context impl.\n")

    assert updater.current_revision() is None


def test_wait_healthy_reports_an_unreachable_server(updater, monkeypatch):
    def _refused(*args, **kwargs):
        raise urllib.error.URLError("connection refused")

    monkeypatch.setattr(self_update.urllib.request, "urlopen", _refused)
    monkeypatch.setattr(self_update.time, "sleep", lambda s: None)

    with pytest.raises(StepFailed) as exc:
        updater.wait_healthy("0.2.0", 0.0, "verify")

    assert exc.value.detail.startswith("GET / failed")


class _Response:
    def __init__(self, body: dict):
        self._body = json.dumps(body).encode()

    def read(self):
        return self._body

    def __enter__(self):
        return self

    def __exit__(self, *exc):
        return False


def test_wait_healthy_survives_a_half_written_reply(updater, monkeypatch):
    """A worker restarting mid-answer raises http.client errors, which aren't
    OSErrors: they must end as a failed step, never escape the rollback."""

    def _cut(*args, **kwargs):
        raise http.client.BadStatusLine("")

    monkeypatch.setattr(self_update.urllib.request, "urlopen", _cut)
    monkeypatch.setattr(self_update.time, "sleep", lambda s: None)
    with pytest.raises(StepFailed) as exc:
        updater.wait_healthy("0.2.0", 0.0, "verify")
    assert "BadStatusLine" in exc.value.detail


def test_wait_healthy_survives_an_answer_that_isn_t_an_object(updater, monkeypatch):
    class _List(_Response):
        def __init__(self):
            self._body = b"[]"

    monkeypatch.setattr(self_update.urllib.request, "urlopen", lambda *a, **kw: _List())
    monkeypatch.setattr(updater, "_worker_started_at", lambda: 1.0)
    monkeypatch.setattr(self_update.time, "sleep", lambda s: None)
    with pytest.raises(StepFailed) as exc:
        updater.wait_healthy("0.2.0", 0.0, "verify")
    assert exc.value.detail == "server reports version None, expected '0.2.0'"


def test_wait_healthy_ignores_the_old_worker_answering(updater, monkeypatch):
    monkeypatch.setattr(self_update.urllib.request, "urlopen", lambda *a, **kw: _Response({"version": "0.2.0"}))
    monkeypatch.setattr(self_update.time, "sleep", lambda s: None)
    # no worker marker written: nothing has restarted since the swap

    with pytest.raises(StepFailed) as exc:
        updater.wait_healthy("0.2.0", 0.0, "verify")

    assert exc.value.detail == "no new worker started"


class _FakeClock:
    """Stands in for the ``time`` module inside self_update: ``sleep`` moves
    the clock on instead of waiting."""

    def __init__(self):
        self.now = 1000.0

    def monotonic(self) -> float:
        return self.now

    def time(self) -> float:
        return self.now

    def sleep(self, seconds: float) -> None:
        self.now += seconds


def _count_touches(updater, monkeypatch, on_touch=None) -> list[float]:
    touches: list[float] = []
    original = Updater.touch_reload

    def _touch(self, step):
        touches.append(self_update.time.monotonic())
        if on_touch:
            on_touch(len(touches))
        return original(self, step)

    monkeypatch.setattr(Updater, "touch_reload", _touch)
    return touches


def test_wait_healthy_asks_again_while_the_old_worker_answers(updater, monkeypatch):
    monkeypatch.setattr(self_update, "time", _FakeClock())
    monkeypatch.setattr(self_update.urllib.request, "urlopen", lambda *a, **kw: _Response({"version": "0.2.0"}))
    updater.health_timeout = 25
    touches = _count_touches(updater, monkeypatch)

    with pytest.raises(StepFailed) as exc:
        updater.wait_healthy("0.2.0", 0.0, "verify")

    assert exc.value.detail == "no new worker started"
    assert touches == [1010.0, 1020.0]


def test_wait_healthy_stops_asking_once_a_new_worker_answers(updater, monkeypatch):
    clock = _FakeClock()
    monkeypatch.setattr(self_update, "time", clock)
    monkeypatch.setattr(self_update.urllib.request, "urlopen", lambda *a, **kw: _Response({"version": "0.2.0"}))
    updater.health_timeout = 60

    def _new_worker(_count):
        marker = {"started_at": clock.now + 1}
        (updater.logs / self_update.WORKER_MARKER).write_text(json.dumps(marker), encoding="utf-8")

    touches = _count_touches(updater, monkeypatch, on_touch=_new_worker)

    updater.wait_healthy("0.2.0", 0.0, "verify")

    assert touches == [1010.0]


def test_wait_healthy_leaves_a_silent_server_alone(updater, monkeypatch):
    def _refused(*_a, **_kw):
        raise OSError("connection refused")

    monkeypatch.setattr(self_update, "time", _FakeClock())
    monkeypatch.setattr(self_update.urllib.request, "urlopen", _refused)
    updater.health_timeout = 30
    touches = _count_touches(updater, monkeypatch)

    with pytest.raises(StepFailed) as exc:
        updater.wait_healthy("0.2.0", 0.0, "verify")

    assert "connection refused" in exc.value.detail
    assert touches == []


def test_wait_healthy_fails_the_step_when_the_retouch_fails(updater, monkeypatch):
    monkeypatch.setattr(self_update, "time", _FakeClock())
    monkeypatch.setattr(self_update.urllib.request, "urlopen", lambda *a, **kw: _Response({"version": "0.2.0"}))
    (updater.repo / self_update.CODE_DIR / "renar_backend" / "__init__.py").unlink()  # nothing left to touch
    updater.health_timeout = 30

    with pytest.raises(StepFailed) as exc:
        updater.wait_healthy("0.2.0", 0.0, "rollback-verify")

    assert exc.value.step == "rollback-verify"
    assert exc.value.detail.startswith("touch ")


@pytest.mark.parametrize("content", ["not json", '{"other": 1}', '{"started_at": null}'])
def test_unreadable_worker_marker_counts_as_no_new_worker(updater, content):
    (updater.logs / self_update.WORKER_MARKER).write_text(content, encoding="utf-8")

    assert updater._worker_started_at() is None


def test_a_corrupt_worker_marker_is_logged_as_a_warning(updater, caplog):
    """Regression: a corrupt marker was ignored with no word in the log."""
    (updater.logs / self_update.WORKER_MARKER).write_text("not json", encoding="utf-8")

    with caplog.at_level(logging.WARNING, logger=self_update.__name__):
        assert updater._worker_started_at() is None

    assert f"unreadable {self_update.WORKER_MARKER}" in caplog.text


def test_a_missing_worker_marker_is_normal_and_not_logged(updater, caplog):
    with caplog.at_level(logging.WARNING, logger=self_update.__name__):
        assert updater._worker_started_at() is None

    assert not caplog.records


def test_a_migrated_schema_with_no_known_revision_is_logged_and_not_downgraded(updater, monkeypatch, caplog):
    """Regression: the downgrade was skipped with no word in the log."""
    calls = []
    monkeypatch.setattr(updater, "run", lambda *args, **kwargs: calls.append(args))
    updater.migrated = True
    updater.from_revision = None

    with caplog.at_level(logging.WARNING, logger=self_update.__name__):
        assert updater.rollback_downgrade() is None

    assert calls == []
    assert "previous revision is unknown" in caplog.text


# ---------------------------------------------------------------------------
# main
# ---------------------------------------------------------------------------


def test_main_records_a_crash_outside_any_step(updater, monkeypatch):
    (updater.logs / self_update.LOCK_FILE).write_text("{}", encoding="utf-8")

    def _crash(self):
        raise RuntimeError("unexpected")

    monkeypatch.setattr(Updater, "update", _crash)
    argv = [
        "--repo", str(updater.repo), "--uv", "uv", "--mode", "tarball", "--stage", str(updater.source.stage_dir),
        "--from-version", "0.1.0", "--to-version", "0.2.0", "--base-url", "http://127.0.0.1:1",
        "--log-path", str(updater.log_path),
    ]  # fmt: skip
    handlers_before = list(self_update._log.handlers)

    assert self_update.main(argv) == 1

    record = json.loads((updater.logs / self_update.STATUS_FILE).read_text(encoding="utf-8"))
    assert (record["status"], record["failed_step"]) == ("failed", "helper")
    assert "RuntimeError('unexpected')" in record["error"]
    assert not (updater.logs / self_update.LOCK_FILE).exists()
    assert "self-update crashed" in updater.log_path.read_text(encoding="utf-8")
    assert self_update._log.handlers == handlers_before  # its log handler is detached again
