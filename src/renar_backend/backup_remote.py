#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/21 18:57:56.162516
Revised: 2026/12/14 03:00:17.640250

The prod VPS as seen by ``backup-pull``: what it offers (``Remote``) and the
real thing reached with the system ``ssh``/``scp`` (``SshRemote``). Kept apart
from the pull logic so tests drive that logic with a local fake.
"""

import re
import subprocess  # nosec B404  # argv lists only, never a local shell
import tarfile
import threading
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass
from pathlib import Path
from typing import Protocol

REMOTE_DUMP_DIR = "/var/backups/renar"
REMOTE_MEDIA_DIR = "/opt/renar-backend/media"
DUMP_NAME = re.compile(r"^renar-(\d{4}-\d{2}-\d{2})\.dump$")
# A link that goes silent ends after a minute (4 unanswered probes) instead
# of hanging the daily task forever; a slow transfer answers the probes.
SSH_OPTS = [
    *("-o", "BatchMode=yes"),
    *("-o", "ConnectTimeout=20"),
    *("-o", "ServerAliveInterval=15"),
    *("-o", "ServerAliveCountMax=4"),
]


# The longest each call may take. A link that stays up but never finishes the
# command (Windows' own OpenSSH 8.1 has been seen to, run from a scheduled task)
# would otherwise hold the daily task until Task Scheduler kills it two hours on.
COMMAND_SECONDS = 300
COPY_SECONDS = 1800


class BackupError(RuntimeError):
    """A step of the pull failed; the message says which and why."""


@dataclass(frozen=True)
class RemoteFile:
    path: str  # relative, POSIX separators
    size: int
    mtime: int  # whole seconds


class Remote(Protocol):
    def list_dumps(self) -> list[str]: ...
    def read_text(self, path: str) -> str: ...
    def copy(self, path: str, local: Path) -> None: ...
    def list_media(self) -> list[RemoteFile]: ...
    def fetch_media(self, paths: list[str], dest: Path) -> None: ...


class SshRemote:
    """The prod VPS, reached with the system ``ssh``/``scp`` and the user's key."""

    def __init__(self, host: str):
        self.host = host

    def _ssh(self, command: str) -> str:
        what = f"ssh {self.host} {command!r}"
        return run_command(CommandSpec(what, ["ssh", *SSH_OPTS, self.host, command], COMMAND_SECONDS)).stdout

    def list_dumps(self) -> list[str]:
        return [n for n in self._ssh(f"ls -1 {REMOTE_DUMP_DIR}").split() if DUMP_NAME.match(n)]

    def read_text(self, path: str) -> str:
        return self._ssh(f"cat {path}")

    def copy(self, path: str, local: Path) -> None:
        argv = ["scp", "-q", *SSH_OPTS, f"{self.host}:{path}", str(local)]
        run_command(CommandSpec(f"scp {path}", argv, COPY_SECONDS))

    def list_media(self) -> list[RemoteFile]:
        out = self._ssh(f"cd {REMOTE_MEDIA_DIR} && find . -type f -printf '%P\\t%s\\t%T@\\n'")
        return [parse_listing_line(line) for line in out.splitlines() if line]

    def fetch_media(self, paths: list[str], dest: Path) -> None:
        """Stream the files as one tar over SSH and unpack them under ``dest``."""
        command = f"tar -C {REMOTE_MEDIA_DIR} -cf - --null -T -"
        stream_tar(["ssh", *SSH_OPTS, self.host, command], paths, dest)


def _expire(proc: subprocess.Popen, expired: threading.Event) -> None:
    """The deadline passed: flag it and kill the stalled process."""
    expired.set()
    proc.kill()


def _read_text(stream) -> str:
    return stream.read().decode(errors="replace").strip()


def _unpack(proc: subprocess.Popen, paths: list[str], dest: Path) -> str | None:
    """Send the file list, unpack the tar it answers with; the failure text, or None.

    The list is written on its own thread: tar starts answering before it has
    read every name, so a list larger than the pipe's buffer, written before the
    answer is read, would leave both sides waiting on each other."""
    sent: list[OSError] = []
    writer = threading.Thread(target=_send_list, args=(proc, paths, sent), daemon=True)
    writer.start()
    try:
        with tarfile.open(fileobj=proc.stdout, mode="r|") as archive:
            archive.extractall(dest, filter="data")
    except (tarfile.TarError, OSError) as exc:
        proc.kill()
        return str(exc) or type(exc).__name__
    except BaseException:
        proc.kill()  # the writer may be blocked on this child's stdin: free it before the join
        raise
    finally:
        writer.join()
    return f"sending the file list: {sent[0]}" if sent else None


def _send_list(proc: subprocess.Popen, paths: list[str], sent: list[OSError]) -> None:
    """Write the NUL-separated file list to tar's stdin and close it; a failure goes in ``sent``."""
    try:
        proc.stdin.write(b"".join(p.encode() + b"\0" for p in paths))
        proc.stdin.close()
    except OSError as exc:
        sent.append(exc)


def _start_tar(argv: list[str], what: str) -> subprocess.Popen:
    try:
        return subprocess.Popen(  # nosec B603  # argv list, no shell; the system's own ssh
            argv, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE
        )
    except OSError as exc:
        raise BackupError(f"{what} couldn't start: {exc}") from None


def stream_tar(argv: list[str], paths: list[str], dest: Path) -> None:
    """Run ``argv`` (a tar on its stdout) for ``paths`` and unpack the stream under ``dest``.

    The whole transfer is bounded by COPY_SECONDS: a stalled process is killed
    and reported, never left holding the daily task. stderr is read on its own
    thread, so chatty output can't fill its pipe and stall the tar stream.
    """
    what = f"fetching {len(paths)} image(s)"
    proc = _start_tar(argv, what)
    expired = threading.Event()
    deadline = threading.Timer(COPY_SECONDS, _expire, (proc, expired))
    with proc, ThreadPoolExecutor(max_workers=1) as pool:
        stderr = pool.submit(_read_text, proc.stderr)
        deadline.start()
        try:
            failure = _unpack(proc, paths, dest)
            proc.wait()
        finally:
            deadline.cancel()
            # Any other exception (UnicodeError, KeyboardInterrupt) leaves the
            # child running, and its stderr reader would then block the pool's exit.
            if proc.poll() is None:
                proc.kill()
                proc.wait()
        detail = stderr.result()
    if expired.is_set():
        raise BackupError(f"{what} gave no answer in {COPY_SECONDS} s")
    if failure or proc.returncode != 0:
        reasons = "; ".join(part for part in (detail, failure) if part)
        raise BackupError(f"{what} failed ({proc.returncode}): {reasons}")


@dataclass(frozen=True)
class CommandSpec:
    """One external command: ``what`` names it in errors, ``argv`` runs it (no
    shell), ``seconds`` bounds it, ``error`` is what a failure raises, and
    ``stdin`` is the open file it reads (empty unless given, never the console)."""

    what: str
    argv: list[str]
    seconds: int
    error: type[RuntimeError] = BackupError
    stdin: object = subprocess.DEVNULL


def run_command(spec: CommandSpec) -> subprocess.CompletedProcess:
    """The command's output, or ``spec.error`` naming it and why. Shared with
    deploy_remote, which raises DeployError."""
    try:
        done = subprocess.run(  # nosec B603  # argv list, no shell; the system's own ssh
            spec.argv,
            stdin=spec.stdin,
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",  # a server's stray byte must not turn a failure into a crash
            timeout=spec.seconds,
            check=False,
        )
    except subprocess.TimeoutExpired:
        raise spec.error(f"{spec.what} gave no answer in {spec.seconds} s") from None
    except OSError as exc:  # no ssh/scp on PATH, or it couldn't be started
        raise spec.error(f"{spec.what} couldn't start: {exc}") from None
    if done.returncode != 0:
        raise spec.error(f"{spec.what} failed ({done.returncode}): {done.stderr.strip()}")
    return done


def parse_listing_line(line: str) -> RemoteFile:
    path, size, mtime = line.split("\t")
    return RemoteFile(path, int(size), int(float(mtime)))
