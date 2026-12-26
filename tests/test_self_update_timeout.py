#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/26 03:29:15.774806
Revised: 2026/12/26 03:30:40.962073

A self-update step that takes too long (self_update._run_command): it is killed with
everything it started, on every system.
"""

import contextlib
import socket
import subprocess
import sys
from types import SimpleNamespace

import pytest
from _waits import PATIENCE_S

from renar_backend import self_update

# The grandchild holds a connection to the test open while it lives. One left alive says so in the end.
_GRANDCHILD = f"""\
import socket, sys
test = socket.create_connection(("127.0.0.1", int(sys.argv[1])))
test.settimeout({PATIENCE_S})
try:
    test.recv(1)
except TimeoutError:
    test.sendall(b"x")
"""
_PARENT = """\
import subprocess, sys
subprocess.Popen([sys.executable, "-c", *sys.argv[1:]]).wait()
"""


def test_a_step_that_times_out_takes_its_children_with_it(monkeypatch, tmp_path):
    """The migration that `uv run` started must not go on during the rollback."""
    kill, grandchildren = self_update._kill_tree, []
    monkeypatch.setattr(self_update, "STEP_TIMEOUT_SECONDS", 0.1)
    monkeypatch.setattr(self_update, "KILL_TIMEOUT_SECONDS", PATIENCE_S)

    with socket.create_server(("127.0.0.1", 0)) as listener:
        listener.settimeout(PATIENCE_S)

        def kill_once_the_grandchild_runs(proc) -> None:
            grandchildren.append(listener.accept()[0])
            kill(proc)

        monkeypatch.setattr(self_update, "_kill_tree", kill_once_the_grandchild_runs)
        port = str(listener.getsockname()[1])
        with pytest.raises(subprocess.TimeoutExpired):
            self_update._run_command([sys.executable, "-c", _PARENT, _GRANDCHILD, port], tmp_path)

    (grandchild,) = grandchildren
    with grandchild:
        grandchild.settimeout(2 * PATIENCE_S)  # longer than one left alive waits before it says so
        with contextlib.suppress(ConnectionResetError):  # how Windows says that the other end was killed
            assert grandchild.recv(1) == b""


@pytest.mark.parametrize("name", ["nt", "posix"])
def test_kill_tree_per_platform(monkeypatch, name):
    calls = []
    monkeypatch.setattr(self_update, "os", SimpleNamespace(name=name, killpg=lambda *a: calls.append(a)))
    monkeypatch.setattr(self_update, "signal", SimpleNamespace(SIGKILL=9))
    monkeypatch.setattr(self_update.subprocess, "run", lambda cmd, **kw: calls.append(tuple(cmd)))

    self_update._kill_tree(SimpleNamespace(pid=77))

    assert calls == [("taskkill", "/F", "/T", "/PID", "77") if name == "nt" else (77, 9)]
