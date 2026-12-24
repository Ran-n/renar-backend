#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/13 21:58:49.047710
Revised: 2026/12/24 20:21:41.443763

backup_remote.stream_tar: the tar stream behind backup-pull's image copy.
A stalled or failed transfer, chatty stderr, a long file list, output that
isn't a tar and an unexpected error each end the copy, never hang it.
"""

import subprocess
import sys
import time
from types import SimpleNamespace

import pytest
from _waits import PATIENCE_S

from renar_backend import backup_remote
from renar_backend.backup_remote import BackupError


def _python(script: str) -> list[str]:
    return [sys.executable, "-c", script]


@pytest.mark.regression
def test_stream_tar_ends_a_stalled_transfer_at_the_deadline(monkeypatch, tmp_path):
    """A link that stays up but never sends a byte used to hold the task forever."""
    monkeypatch.setattr(backup_remote, "COPY_SECONDS", 1)
    with pytest.raises(BackupError, match="gave no answer in 1 s"):
        backup_remote.stream_tar(_python("import time; time.sleep(600)"), ["p/x"], tmp_path)


@pytest.mark.regression
def test_stream_tar_drains_stderr_while_the_tar_streams(monkeypatch, tmp_path):
    """stderr written ahead of the tar used to fill its pipe and deadlock the
    transfer; the deadline turns any such stall into a failure, not a hang."""
    monkeypatch.setattr(backup_remote, "COPY_SECONDS", PATIENCE_S)
    script = "import sys; sys.stderr.write('e' * 300000); sys.stdout.buffer.write(bytes(1024))"
    backup_remote.stream_tar(_python(script), ["p/x"], tmp_path)


# A tar that answers (a 300 kB member) before it reads its list of names.
_ANSWER_FIRST = (
    "import io, sys, tarfile; buf = io.BytesIO(); tar = tarfile.open(fileobj=buf, mode='w'); "
    "info = tarfile.TarInfo('p/x'); info.size = 300000; tar.addfile(info, io.BytesIO(bytes(300000))); "
    "tar.close(); sys.stdout.buffer.write(buf.getvalue()); sys.stdout.flush(); sys.stdin.buffer.read()"
)


@pytest.mark.regression
def test_stream_tar_sends_a_long_file_list_while_the_tar_streams(monkeypatch, tmp_path):
    """tar answers before it has read every name: a list larger than the pipe
    buffer, written before reading the answer, left both sides waiting."""
    monkeypatch.setattr(backup_remote, "COPY_SECONDS", PATIENCE_S)
    names = [f"media/images/{n:064x}" for n in range(20000)]
    backup_remote.stream_tar(_python(_ANSWER_FIRST), names, tmp_path)
    assert (tmp_path / "p" / "x").stat().st_size == 300000


def test_stream_tar_reports_a_file_list_that_could_not_be_sent(monkeypatch, tmp_path):
    def _refused(proc, paths, sent):
        proc.stdin.close()
        sent.append(BrokenPipeError("the pipe is closed"))

    monkeypatch.setattr(backup_remote, "_send_list", _refused)
    with pytest.raises(BackupError, match="sending the file list: the pipe is closed"):
        backup_remote.stream_tar(_python(_ANSWER_FIRST), ["p/x"], tmp_path)


def test_stream_tar_names_a_failed_process_and_its_stderr(tmp_path):
    with pytest.raises(BackupError, match=r"failed \(3\): boom"):
        backup_remote.stream_tar(_python("import sys; sys.stderr.write('boom'); sys.exit(3)"), ["p/x"], tmp_path)


def test_stream_tar_reports_output_that_is_not_a_tar(tmp_path):
    script = "import sys; sys.stdout.buffer.write(b'this is not a tar archive' * 100)"
    with pytest.raises(BackupError, match=r"failed \(0\): "):
        backup_remote.stream_tar(_python(script), ["p/x"], tmp_path)


def test_stream_tar_reports_a_program_that_cannot_start(tmp_path):
    with pytest.raises(BackupError, match="couldn't start"):
        backup_remote.stream_tar(["renar-no-such-program-xyz"], ["p/x"], tmp_path)


@pytest.mark.parametrize("error", [UnicodeError("bad file name"), KeyboardInterrupt()], ids=["unicode", "interrupt"])
def test_stream_tar_kills_the_child_when_unpacking_fails_outside_tar_and_os_errors(monkeypatch, tmp_path, error):
    """Only TarError and OSError were handled: any other exception left ssh
    running with its stderr reader blocked, so the daily task hung."""
    children = []
    real_popen = subprocess.Popen

    def recording_popen(*args, **kwargs):
        child = real_popen(*args, **kwargs)
        children.append(child)
        return child

    def broken_unpack(proc, paths, dest):
        raise error

    monkeypatch.setattr(backup_remote.subprocess, "Popen", recording_popen)
    monkeypatch.setattr(backup_remote, "_unpack", broken_unpack)
    monkeypatch.setattr(backup_remote, "COPY_SECONDS", 5 * PATIENCE_S)
    started = time.monotonic()
    with pytest.raises(type(error)):
        backup_remote.stream_tar(_python("import time; time.sleep(600)"), ["p/x"], tmp_path)
    assert time.monotonic() - started < PATIENCE_S
    assert children[0].poll() is not None


def test_unpack_frees_the_list_writer_when_tar_fails_outside_tar_and_os_errors(monkeypatch, tmp_path):
    """Regression: the list writer sat blocked on the child's stdin, and the
    join waited out COPY_SECONDS (30 min) before anything killed the child."""

    def refuse(*args, **kwargs):
        raise ValueError("tar refused a member")

    monkeypatch.setattr(backup_remote.tarfile, "open", refuse)
    names = [f"media/images/{n:064x}" for n in range(20000)]  # more than a pipe holds: the writer blocks
    with subprocess.Popen(
        _python("import time; time.sleep(600)"), stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE
    ) as proc:
        started = time.monotonic()
        with pytest.raises(ValueError, match="tar refused"):
            backup_remote._unpack(proc, names, tmp_path)
        assert time.monotonic() - started < PATIENCE_S
        proc.wait(timeout=PATIENCE_S)  # killed: Windows ends it a moment after the call returns


def test_a_file_list_the_child_refuses_is_recorded_for_the_caller():
    class RefusingStdin:
        def write(self, data):
            raise BrokenPipeError("the pipe is closed")

        def close(self):
            pass

    sent: list[OSError] = []
    backup_remote._send_list(SimpleNamespace(stdin=RefusingStdin()), ["p/x"], sent)
    assert [str(exc) for exc in sent] == ["the pipe is closed"]
