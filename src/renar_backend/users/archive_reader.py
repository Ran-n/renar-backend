#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/25 13:46:38.336505
Revised: 2026/12/23 13:25:45.606061

Uploaded 7z archives, read in a child process (archive_worker.py). py7zr
trusts what an archive says of itself (a file under 1 KB can take gigabytes or
hours to open), so the limits that hold are the operating system's, on that
process: its memory and its time.
"""

import io
import json
import logging
import signal
import subprocess  # nosec B404
import sys
import threading
import zipfile

from . import archive_worker
from .import_limits import (
    MAX_ARCHIVE_ENTRIES,
    MAX_READ_BYTES,
    MAX_UNPACKED_BYTES,
    ImportTooLargeError,
    RepeatedMemberError,
    UnreadableImportError,
)

_log = logging.getLogger(__name__)

_SIGNATURE = b"7z\xbc\xaf\x27\x1c"

LIMITS = {
    "entries": MAX_ARCHIVE_ENTRIES,
    "header_bytes": 16 * 1024 * 1024,
    "unpacked_bytes": MAX_UNPACKED_BYTES,
    "read_bytes": MAX_READ_BYTES,
    # the upload (up to 200 MiB), the files read from it (64 MiB) and py7zr
    # itself: 300 MiB measured for a 169 MiB upload read for 56 MiB, so about
    # 340 MiB at those limits, with room left for what Linux counts besides
    "memory_bytes": 512 * 1024 * 1024,
    "seconds": 60,
}
# One at a time: the server has 1 GB of memory, and the upload being read is
# held in it as well.
_slots = threading.Semaphore(1)

_ANSWERS = {archive_worker.EXIT_OK, archive_worker.EXIT_MISSING}
_REFUSALS = {
    archive_worker.EXIT_UNREADABLE: UnreadableImportError,
    archive_worker.EXIT_REPEATED: RepeatedMemberError,
    archive_worker.EXIT_TOO_LARGE: ImportTooLargeError,
}


class ReaderStoppedError(RuntimeError):
    """The server is shutting down."""


class WorkerFailedError(RuntimeError):
    """The 7z worker exited in a way no answer or refusal describes."""


class _Workers:
    """The running workers, for a shutdown not to wait for them."""

    def __init__(self) -> None:
        self._lock = threading.Lock()
        self._running: set[subprocess.Popen] = set()
        self._stopped = False

    def start(self, argv: list[str]) -> subprocess.Popen:
        pipe = subprocess.PIPE
        with self._lock:
            if self._stopped:
                raise ReaderStoppedError
            # no shell, and the names asked for are fixed ones or images/<hash>.jpg
            try:
                worker = subprocess.Popen(argv, stdin=pipe, stdout=pipe, stderr=pipe)  # nosec B603
            except OSError as exc:  # the interpreter or the worker file can't be started
                _log.error("the 7z worker could not start: %s", type(exc).__name__)
                raise WorkerFailedError("the 7z worker could not start") from exc
            self._running.add(worker)
        return worker

    def ended(self, worker: subprocess.Popen) -> None:
        """Raises for one that stop() ended: its exit code says nothing."""
        with self._lock:
            self._running.discard(worker)
            if self._stopped:
                raise ReaderStoppedError

    def allow(self) -> None:
        with self._lock:
            self._stopped = False

    def stop(self) -> None:
        with self._lock:
            self._stopped = True
            for worker in self._running:
                worker.kill()


_workers = _Workers()
allow = _workers.allow
stop = _workers.stop


def holds(data: bytes, name: str) -> bool:
    """Whether the archive lists `name`."""
    if not data.startswith(_SIGNATURE):
        return False
    return _work(data, "holds", name).returncode == archive_worker.EXIT_OK


def read(data: bytes, names: tuple[str, ...]) -> dict[str, bytes]:
    """Those of `names` the archive holds, unpacked."""
    done = _work(data, "read", *names)
    with zipfile.ZipFile(io.BytesIO(done.stdout)) as members:
        return {name: members.read(name) for name in members.namelist()}


def _work(data: bytes, *command: str) -> subprocess.CompletedProcess:
    """The worker's answer; raises when it gave none."""
    with _slots:
        done = _run([sys.executable, "-I", archive_worker.__file__, json.dumps(LIMITS), *command], data)
    if done.returncode in _ANSWERS:
        return done
    # py7zr's stderr names the files inside the archive, which are the user's
    # own: it goes to DEBUG only, and the INFO line and the error carry no names.
    reason = done.stderr.decode(errors="replace").strip()[-300:]
    _log.debug("7z worker stderr for a %d-byte upload: %s", len(data), reason)
    _log.info("a 7z upload of %d bytes was not read (exit %d)", len(data), done.returncode)
    if -done.returncode in {signal.SIGTERM, signal.SIGINT}:  # sent to the server and its children alike
        raise ReaderStoppedError
    if done.returncode < 0:  # it reached a limit, or crashed at one
        raise ImportTooLargeError
    if done.returncode in _REFUSALS:
        raise _REFUSALS[done.returncode]
    raise WorkerFailedError(f"the 7z worker failed (exit {done.returncode})")


def _run(argv: list[str], data: bytes) -> subprocess.CompletedProcess:
    worker = _workers.start(argv)
    try:
        out, err = worker.communicate(data, timeout=LIMITS["seconds"])
    except subprocess.TimeoutExpired:
        worker.kill()
        worker.communicate()
        _log.warning("a 7z upload of %d bytes took too long to read", len(data))
        raise ImportTooLargeError from None
    finally:
        _workers.ended(worker)
    return subprocess.CompletedProcess(argv, worker.returncode, out, err)
