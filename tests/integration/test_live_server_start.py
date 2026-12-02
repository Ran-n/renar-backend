#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 08:56:48.811791
Revised: 2026/12/01 10:28:43.146592

A live test server that fails to start leaves nothing behind: its process
is stopped and its log file deleted, and the failure is still reported.
"""

import sys
import tempfile
from pathlib import Path

import pytest

from .conftest import _free_port, serving


def _itest_logs() -> set[Path]:
    return set(Path(tempfile.gettempdir()).glob("renar-itest-*.log"))


def test_a_server_that_dies_at_start_leaves_no_process_or_log(monkeypatch):
    before = _itest_logs()
    procs = []
    from . import conftest

    real_spawn = conftest._spawn_logged

    def spawn(*args, **kwargs):
        procs.append(result := real_spawn(*args, **kwargs))
        return result

    monkeypatch.setattr(conftest, "_spawn_logged", spawn)
    port = _free_port()
    with (
        pytest.raises(pytest.fail.Exception, match="failed to start"),
        serving([sys.executable, "-c", "import sys; print('boom'); sys.exit(3)"], port),
    ):
        pass  # never reached

    proc, log_path, _ = procs[0]
    assert proc.poll() is not None
    assert not log_path.exists() and _itest_logs() <= before
