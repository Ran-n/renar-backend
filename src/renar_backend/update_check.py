#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/09 23:36:18.387223
Revised: 2026/12/07 15:39:12.345643

The server's side of the admin panel's one-click update: whether an update
is available or blocked (``check``), getting it ready (``prepare``),
starting the detached helper (``launch``, see self_update.py), and reading
its last outcome (``last_result``).

Two sources, picked by what the project directory is:

* a **git checkout** (``.git`` present) fast-forwards to ``origin/master``.
  Only a clean ``master`` with no unpushed commits is allowed: the rollback
  is a ``git reset --hard`` to the old commit, which must never throw away
  uncommitted work (a second editor often has some in a checkout), and an
  update must never create a merge commit.
* anything else (a tarball deploy, like prod) installs the latest release's
  ``renar_backend-<version>.tar.gz``, refused unless its ``.tar.gz.minisig``
  is signed with a built-in release key (release_signature.py) and states
  the ``.tar.gz.b3`` BLAKE3 sum published with it, and the bytes match both.
  ``prepare`` checks the signature before downloading the tarball, then
  checks and unpacks it before the helper starts.

The server must be running under ``uv run be`` (uvicorn's reloader), which
writes logs/be.pid: the update restarts the worker by changing files, never
by stopping the process, so it works the same under systemd or a console,
on any OS. Each worker writes logs/be-worker.json on startup so the helper
can tell a fresh worker from the old one.
"""

# File-size reason: one cohesive unit for now; splitting it is tracked as B29.

import importlib.util
import json
import logging
import os
import shutil
import subprocess  # nosec B404  # fixed argv lists only, never a shell
import sys
import tarfile
import time
import tomllib
from collections.abc import Iterable
from dataclasses import dataclass, field
from datetime import UTC, datetime
from pathlib import Path
from typing import BinaryIO

import blake3
import httpx

from . import release_signature, self_update
from .config import settings

_log = logging.getLogger(__name__)

REPO = Path(__file__).resolve().parents[2]
PACKAGE = "renar_backend"
HTTP_TIMEOUT_SECONDS = 20
MAX_TARBALL_BYTES = 100 * 1024 * 1024
_MIB = 1024 * 1024
MAX_UNPACKED_BYTES = 300 * _MIB  # a release is source and lock files: a few MB
MAX_NOTES_CHARS = 4000
STALE_LOCK_SECONDS = 15 * 60
SERVER_PID_FILE = "be.pid"
MODE_GIT = self_update.MODE_GIT
MODE_TARBALL = self_update.MODE_TARBALL
BRANCH = "master"
REMOTE = "origin"
GIT_TIMEOUT_SECONDS = 30
MAX_LISTED_COMMITS = 50
_USER_AGENT = "renar-backend-self-update"


def _repo(repo: Path | None) -> Path:
    # Resolved per call (not as a default argument) so tests can point REPO elsewhere.
    return REPO if repo is None else repo


def logs_dir(repo: Path | None = None) -> Path:
    return _repo(repo) / "logs"


def work_dir(repo: Path | None = None) -> Path:
    """Where the unpacked release and the previous files live during an
    update; inside the project so every move is a same-filesystem rename."""
    return _repo(repo) / self_update.WORK_DIR


@dataclass
class UpdateStatus:
    mode: str = MODE_TARBALL
    current_version: str = ""
    # the newer version: the release's in tarball mode, origin/master's pyproject.toml in git mode
    latest_version: str | None = None
    blocked_reason: str | None = None
    retryable: bool = False  # a failed lookup (release feed or git fetch): the page's check button says "Retry"
    checked_at: datetime = field(default_factory=lambda: datetime.now(UTC))  # when check() built this
    # tarball mode
    release_url: str = ""  # the release's web page
    release_notes: str = ""
    tarball_url: str = ""
    checksum_url: str = ""
    signature_url: str = ""
    # git mode
    branch: str = ""
    head_sha: str = ""
    remote_sha: str = ""
    behind: list[str] = field(default_factory=list)  # "<short sha> <subject>", newest first
    behind_count: int = 0
    dirty_paths: list[str] = field(default_factory=list)

    @property
    def available(self) -> bool:
        if self.blocked_reason is not None:
            return False
        if self.mode == MODE_GIT:
            return self.behind_count > 0
        if self.latest_version is None:
            return False
        return parse_version(self.latest_version) > parse_version(self.current_version)


class UpdateError(Exception):
    pass


class GitError(Exception):
    pass


def mode_of(repo: Path | None = None) -> str:
    return MODE_GIT if (_repo(repo) / ".git").exists() else MODE_TARBALL


def parse_version(text: str) -> tuple[int, ...]:
    """``"v1.2.3"`` -> ``(1, 2, 3)``; anything else raises UpdateError."""
    parts = text.strip().removeprefix("v").split(".")
    if not parts or not all(p.isdigit() for p in parts):
        raise UpdateError(f"not a release version: {text!r}")
    return tuple(int(p) for p in parts)


def tarball_name(version: str) -> str:
    return f"{PACKAGE}-{version}.tar.gz"


def _http() -> httpx.Client:
    return httpx.Client(
        timeout=HTTP_TIMEOUT_SECONDS,
        follow_redirects=True,  # release assets redirect to a CDN
        headers={"User-Agent": _USER_AGENT},
    )


# ---- check ------------------------------------------------------------------


def check(current_version: str, repo: Path | None = None) -> UpdateStatus:
    """The update state of ``repo``: against origin/master for a git
    checkout, against the latest release otherwise. Every problem becomes
    ``blocked_reason``; a failed check is never "Up to date"."""
    repo = _repo(repo)
    status = UpdateStatus(mode=mode_of(repo), current_version=current_version)
    if status.mode == MODE_GIT:
        try:
            status.branch = _git(repo, "rev-parse", "--abbrev-ref", "HEAD").strip()
            status.head_sha = _git(repo, "rev-parse", "HEAD").strip()
        except GitError as exc:
            status.blocked_reason = str(exc)
            return status
    if lock_active(repo):
        status.blocked_reason = "An update is already in progress."
        return status
    server = read_server_pid(repo)
    if server is None or not server.get("reload"):
        status.blocked_reason = (
            "The server wasn't started with `uv run be` (no logs/be.pid), so it can't reload itself; update by hand."
        )
        return status
    if status.mode == MODE_GIT:
        _check_git(repo, status)
    else:
        _check_release(status)
    return status


def _checked_out_clean(repo: Path, status: UpdateStatus) -> bool:
    """False, with ``blocked_reason`` set, when the checkout can't be updated as it stands."""
    if status.branch != BRANCH:
        status.blocked_reason = f"Checked out on {status.branch}; switch to {BRANCH} to update."
        return False
    try:
        porcelain = _git(repo, "status", "--porcelain")
    except GitError as exc:
        status.blocked_reason = str(exc)
        return False
    status.dirty_paths = [line[3:] for line in porcelain.splitlines() if line.strip()]
    if status.dirty_paths:
        status.blocked_reason = "The working tree has uncommitted changes; commit or discard them first."
        return False
    return True


def _check_git(repo: Path, status: UpdateStatus) -> None:
    """Fetch origin's branch, then compare the checkout with it."""
    if not _checked_out_clean(repo, status):
        return
    try:
        _git(repo, "fetch", REMOTE, BRANCH)
    except GitError as exc:
        _log.error("git fetch failed: %s", exc)
        status.blocked_reason = f"Couldn't check for updates: {exc}"
        status.retryable = True
        return
    _compare_with_remote(repo, status)


def _check_git_offline(repo: Path, status: UpdateStatus) -> None:
    """Compare the checkout with the origin branch already on disk, no fetch."""
    if _checked_out_clean(repo, status):
        _compare_with_remote(repo, status)


def _compare_with_remote(repo: Path, status: UpdateStatus) -> None:
    ref = f"{REMOTE}/{BRANCH}"
    try:
        status.remote_sha = _git(repo, "rev-parse", ref).strip()
        if _git(repo, "rev-list", f"{ref}..HEAD").strip():
            status.blocked_reason = "Local commits not pushed; an update would need a merge."
            return
        status.behind_count = int(_git(repo, "rev-list", "--count", f"HEAD..{ref}").strip() or 0)
        if status.behind_count:
            log = _git(repo, "log", f"--max-count={MAX_LISTED_COMMITS}", "--format=%h %s", f"HEAD..{ref}")
            status.behind = log.splitlines()
            status.latest_version = _version_at(repo, ref)
    except GitError as exc:
        status.blocked_reason = str(exc)


def _version_at(repo: Path, ref: str) -> str | None:
    try:
        return tomllib.loads(_git(repo, "show", f"{ref}:pyproject.toml"))["project"]["version"]
    except (GitError, tomllib.TOMLDecodeError, KeyError) as exc:
        _log.error("can't read the version at %s: %s", ref, exc)
        return None


def _git_exe() -> str:
    git = shutil.which("git")
    if git is None:
        raise GitError("git is not installed or not on PATH")
    return git


def _git(repo: Path, *args: str) -> str:
    try:
        proc = subprocess.run(  # nosec B603  # fixed argv, no shell
            [_git_exe(), *args],
            cwd=repo,
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            timeout=GIT_TIMEOUT_SECONDS,
            check=False,
        )
    except subprocess.TimeoutExpired as exc:
        raise GitError(f"git {args[0]} timed out after {GIT_TIMEOUT_SECONDS} s") from exc
    except OSError as exc:
        raise GitError(f"could not run git: {exc}") from exc
    if proc.returncode != 0:
        raise GitError(f"git {' '.join(args)} failed: {(proc.stderr or proc.stdout).strip()}")
    return proc.stdout


def _check_release(status: UpdateStatus) -> None:
    current_version = status.current_version
    try:
        parse_version(current_version)
    except UpdateError as exc:
        status.blocked_reason = f"The running version can't be compared: {exc}"
        return
    try:
        with _http() as client:
            response = client.get(settings.update_release_url, headers={"Accept": "application/json"})
        response.raise_for_status()
        release = response.json()
    except (httpx.HTTPError, ValueError) as exc:
        _log.error("release lookup at %s failed: %s", settings.update_release_url, exc)
        status.blocked_reason = f"Couldn't check for updates: {exc}"
        status.retryable = True
        return
    try:
        _read_release(release, status)
    except UpdateError as exc:
        _log.error("unusable latest release at %s: %s", settings.update_release_url, exc)
        status.blocked_reason = str(exc)


def _read_release(release: object, status: UpdateStatus) -> None:
    if not isinstance(release, dict) or not isinstance(release.get("tag_name"), str):
        raise UpdateError("The release feed answered without a tag_name.")
    version = release["tag_name"].strip().removeprefix("v")
    parse_version(version)
    status.latest_version = version
    status.release_url = str(release.get("html_url") or "")
    status.release_notes = _clip_notes(str(release.get("body") or ""))
    assets = _asset_urls(release.get("assets") or [])
    name = tarball_name(version)
    if name not in assets or f"{name}.b3" not in assets:
        raise UpdateError(f"Release {version} has no {name} with its {name}.b3 checksum.")
    if f"{name}.minisig" not in assets:
        raise UpdateError(f"Blocked: the release isn't signed with this server's key (no {name}.minisig).")
    status.tarball_url = assets[name]
    status.checksum_url = assets[f"{name}.b3"]
    status.signature_url = assets[f"{name}.minisig"]


def _clip_notes(notes: str) -> str:
    return notes if len(notes) <= MAX_NOTES_CHARS else notes[:MAX_NOTES_CHARS] + "\n…"


def _asset_urls(assets: list) -> dict:
    """Download URL by asset name, for the entries that carry one."""
    return {
        a.get("name"): a.get("browser_download_url")
        for a in assets
        if isinstance(a, dict) and a.get("browser_download_url")
    }


# ---- prepare ----------------------------------------------------------------


def prepare(status: UpdateStatus, repo: Path | None = None) -> Path | None:
    """Tarball mode: download the release tarball, check it against its
    ``.b3`` sum and unpack it into the work dir's ``stage``; returns that
    directory. Git mode has nothing to get ready (the fetch already ran):
    returns None. The caller holds the lock. Any problem raises UpdateError."""
    repo = _repo(repo)
    if not status.available:
        raise UpdateError("Nothing newer to install.")
    if status.mode == MODE_GIT:
        return None
    work = work_dir(repo)
    stage = work / self_update.STAGE_DIR
    if stage.exists():
        shutil.rmtree(stage)  # left over from an update that never launched
    work.mkdir(parents=True, exist_ok=True)
    tarball = work / tarball_name(status.latest_version)
    _fetch_checked(status, tarball)
    try:
        _unpack(tarball, stage, status.latest_version)
    except Exception:
        shutil.rmtree(stage, ignore_errors=True)
        raise
    finally:
        tarball.unlink(missing_ok=True)
    return stage


def _fetch_checked(status: UpdateStatus, tarball: Path) -> None:
    """Download the release tarball to ``tarball`` after its signature is
    checked to state its sum, and check the bytes against both; on any
    problem the partial file is gone and UpdateError raised."""
    try:
        with _http() as client:
            expected = _expected_sum(client, status.checksum_url, tarball.name)
            signed = _signed_statement(client, status, tarball.name, blake3_hex=expected)
            actual, blake2b = _download(client, status.tarball_url, tarball)
        if actual != expected:
            raise UpdateError(f"{tarball.name} doesn't match its BLAKE3 sum (got {actual}, expected {expected}).")
        _check_signed_file(signed, blake2b, tarball.name)
    except httpx.HTTPError as exc:
        tarball.unlink(missing_ok=True)
        raise UpdateError(f"Couldn't download the release: {exc}") from exc
    except UpdateError:
        tarball.unlink(missing_ok=True)
        raise
    _log.info("downloaded %s, BLAKE3 %s, signature checked", tarball.name, actual)


def _expected_sum(client: httpx.Client, url: str, name: str) -> str:
    response = client.get(url)
    response.raise_for_status()
    # b3sum format: "<64 hex>  <file name>"
    for line in response.text.splitlines():
        fields = line.split()
        if len(fields) >= 2 and fields[-1].lstrip("*") == name:
            return fields[0].lower()
        if len(fields) == 1:
            return fields[0].lower()
    raise UpdateError(f"{name}.b3 has no sum for {name}.")


def _signed_statement(
    client: httpx.Client, status: UpdateStatus, name: str, *, blake3_hex: str
) -> tuple[release_signature.Minisig, release_signature.ReleaseKey]:
    """The release's signature, checked to be by a built-in key and to state
    this version, file and sum, before a byte of the tarball is fetched."""
    response = client.get(status.signature_url)
    response.raise_for_status()
    if len(response.content) > release_signature.MAX_SIGNATURE_BYTES:
        raise UpdateError(f"{name}.minisig is over {release_signature.MAX_SIGNATURE_BYTES} bytes.")
    try:
        statement = release_signature.Statement(status.latest_version, name, blake3_hex)
        return release_signature.check_statement(response.text, statement)
    except release_signature.SignatureError as exc:
        raise UpdateError(f"Blocked: the release isn't signed with this server's key ({exc}).") from exc


def _check_signed_file(
    signed: tuple[release_signature.Minisig, release_signature.ReleaseKey], blake2b: bytes, name: str
) -> None:
    try:
        release_signature.check_file(*signed, blake2b)
    except release_signature.SignatureError as exc:
        raise UpdateError(f"{name}: {exc}.") from exc


def _download(client: httpx.Client, url: str, dest: Path) -> tuple[str, bytes]:
    with client.stream("GET", url) as response:
        response.raise_for_status()
        with dest.open("wb") as f:
            return _copy_capped(response.iter_bytes(), f, dest.name)


def _copy_capped(chunks: Iterable[bytes], sink: BinaryIO, name: str) -> tuple[str, bytes]:
    """Write every chunk to ``sink`` and return their BLAKE3 hex digest and
    BLAKE2b-512 digest (what the signature covers), refusing once the total
    passes MAX_TARBALL_BYTES."""
    b3, b2 = blake3.blake3(), release_signature.new_blake2b()
    size = 0
    for chunk in chunks:
        size += len(chunk)
        if size > MAX_TARBALL_BYTES:
            raise UpdateError(f"{name} is over {MAX_TARBALL_BYTES // (1024 * 1024)} MB.")
        b3.update(chunk)
        b2.update(chunk)
        sink.write(chunk)
    return b3.hexdigest(), b2.digest()


def _refuse_a_bomb(tar: tarfile.TarFile) -> None:
    """The download is capped, but a few MB of gzip can unpack to far more:
    the members' own sizes are added up before anything is written."""
    total = sum(member.size for member in tar.getmembers())
    if total > MAX_UNPACKED_BYTES:
        raise UpdateError(
            f"the release would unpack to {total // _MIB} MB, over the {MAX_UNPACKED_BYTES // _MIB} MB limit"
        )


def _unpack(tarball: Path, stage: Path, version: str) -> None:
    unpacked = stage.parent / f"{self_update.STAGE_DIR}.unpack"
    shutil.rmtree(unpacked, ignore_errors=True)
    try:
        with tarfile.open(tarball, "r:gz") as tar:
            _refuse_a_bomb(tar)
            tar.extractall(unpacked, filter="data")  # "data" refuses links and paths outside the folder
    except (tarfile.TarError, OSError) as exc:
        shutil.rmtree(unpacked, ignore_errors=True)
        raise UpdateError(f"Couldn't unpack {tarball.name}: {exc}") from exc
    roots = list(unpacked.iterdir())
    if len(roots) != 1 or not roots[0].is_dir():
        shutil.rmtree(unpacked, ignore_errors=True)
        raise UpdateError(f"{tarball.name} should hold one top-level folder, found {len(roots)} entries.")
    os.replace(roots[0], stage)
    unpacked.rmdir()
    (stage / "PKG-INFO").unlink(missing_ok=True)  # sdist metadata, not a project file
    for required in ("pyproject.toml", "uv.lock", "alembic.ini", f"src/{PACKAGE}/__init__.py"):
        if not (stage / required).is_file():
            raise UpdateError(f"{tarball.name} has no {required}.")
    try:
        found = tomllib.loads((stage / "pyproject.toml").read_text(encoding="utf-8"))["project"]["version"]
    except (tomllib.TOMLDecodeError, KeyError) as exc:
        raise UpdateError(f"{tarball.name}'s pyproject.toml has no version: {exc}") from exc
    if found != version:
        raise UpdateError(f"{tarball.name} contains version {found}, not {version}.")


# ---- server / worker markers -------------------------------------------------


def write_server_pid(port: int, scheme: str, repo: Path | None = None) -> Path:
    """Called by ``be`` (the reloader process) before serving."""
    path = logs_dir(repo) / SERVER_PID_FILE
    path.parent.mkdir(parents=True, exist_ok=True)
    record = {
        "pid": os.getpid(),
        "port": port,
        "scheme": scheme,
        "reload": True,
        "dev_deps": importlib.util.find_spec("pytest") is not None,
    }
    path.write_text(json.dumps(record), encoding="utf-8")
    return path


def remove_server_pid(repo: Path | None = None) -> None:
    try:
        (logs_dir(repo) / SERVER_PID_FILE).unlink()
    except FileNotFoundError:
        _log.warning("%s already removed", SERVER_PID_FILE)


def read_server_pid(repo: Path | None = None) -> dict | None:
    try:
        return json.loads((logs_dir(repo) / SERVER_PID_FILE).read_text(encoding="utf-8"))
    except FileNotFoundError:
        return None
    except (OSError, ValueError) as exc:
        _log.error("unreadable %s: %s", SERVER_PID_FILE, exc)
        return None


def write_worker_marker(repo: Path | None = None) -> None:
    """Called from the app's lifespan in each worker; failure is logged, not fatal."""
    path = logs_dir(repo) / self_update.WORKER_MARKER
    try:
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(json.dumps({"pid": os.getpid(), "started_at": time.time()}), encoding="utf-8")
    except OSError:
        _log.exception("could not write %s; a self-update can't confirm this worker", path)


# ---- lock -------------------------------------------------------------------


def _lock_path(repo: Path | None) -> Path:
    return logs_dir(repo) / self_update.LOCK_FILE


def lock_active(repo: Path | None = None) -> bool:
    """A lock renewed in the last 15 min means an update is running (the
    helper renews it at every step); an older one is stale (a helper that
    died) and is removed, logged at WARNING."""
    path = _lock_path(repo)
    try:
        age = time.time() - path.stat().st_mtime
    except FileNotFoundError:
        return False
    if age < STALE_LOCK_SECONDS:
        return True
    _log.warning("removing stale self-update lock (%d min old)", age // 60)
    path.unlink(missing_ok=True)  # a concurrent check may have removed it already
    return False


def take_lock(repo: Path | None = None) -> bool:
    """Exclusive create; False when another update holds it."""
    if lock_active(repo):
        return False
    path = _lock_path(repo)
    path.parent.mkdir(parents=True, exist_ok=True)
    try:
        fd = os.open(path, os.O_CREAT | os.O_EXCL | os.O_WRONLY)
    except FileExistsError:
        return False
    with os.fdopen(fd, "w", encoding="utf-8") as f:
        f.write(json.dumps({"pid": os.getpid(), "taken_at": time.time()}))
    return True


def release_lock(repo: Path | None = None) -> None:
    try:
        _lock_path(repo).unlink()
    except FileNotFoundError:
        _log.warning("self-update lock already released")


# ---- launch -----------------------------------------------------------------


# self-update-<timestamp>.log files are deleted after this many days, the
# same retention as the server's own log files (privacy policy, Retention).
SELF_UPDATE_LOG_RETENTION_DAYS = 30


def prune_self_update_logs(logs: Path, now: float | None = None) -> int:
    """Delete the self-update-*.log files in ``logs`` older than
    SELF_UPDATE_LOG_RETENTION_DAYS; returns how many were deleted."""
    cutoff = (time.time() if now is None else now) - SELF_UPDATE_LOG_RETENTION_DAYS * 86400
    removed = 0
    for path in logs.glob("self-update-*.log"):
        if path.stat().st_mtime < cutoff:
            path.unlink()
            removed += 1
    if removed:
        _log.info("deleted %d self-update log(s) older than %d days", removed, SELF_UPDATE_LOG_RETENTION_DAYS)
    return removed


def _uv_exe() -> str | None:
    # `uv run` exports UV (its own path) to what it runs; fall back to PATH.
    return os.environ.get("UV") or shutil.which("uv")


def _helper_interpreter() -> list[str]:
    """The base interpreter in isolated mode, running self_update.py: outside
    the venv (its packages can be replaced by `uv sync`), no user site, no cwd
    on sys.path. self_update.py imports only the standard library."""
    return [getattr(sys, "_base_executable", sys.executable), "-I", str(Path(self_update.__file__).resolve())]


def _popen_kwargs(repo: Path) -> dict:
    """Popen options for the helper: silent, in the repo, detached."""
    return {
        "cwd": repo,
        "stdin": subprocess.DEVNULL,
        "stdout": subprocess.DEVNULL,
        "stderr": subprocess.DEVNULL,
        "close_fds": True,
        **_detach_kwargs(),
    }


def launch(status: UpdateStatus, stage: Path | None, repo: Path | None = None) -> Path:
    """Start the detached helper (on the unpacked ``stage`` in tarball
    mode); the caller holds the lock (take_lock), which the helper releases
    when done. Returns the helper's log path."""
    repo = _repo(repo)
    server = read_server_pid(repo) or {}
    uv = _uv_exe()
    if uv is None:
        raise RuntimeError("uv not found (no UV variable, not on PATH)")
    stamp = datetime.now().strftime("%Y%m%d-%H%M%S")
    log_path = logs_dir(repo) / f"self-update-{stamp}.log"
    log_path.parent.mkdir(parents=True, exist_ok=True)
    prune_self_update_logs(log_path.parent)
    scheme = server.get("scheme", "http")
    port = server.get("port", 8000)
    cmd = [
        *_helper_interpreter(),
        "--repo",
        str(repo),
        "--uv",
        uv,
        "--mode",
        status.mode,
        *_source_args(status, stage),
        "--from-version",
        status.current_version,
        "--to-version",
        status.latest_version or status.current_version,
        "--base-url",
        f"{scheme}://127.0.0.1:{port}",
        "--log-path",
        str(log_path),
    ]
    if not server.get("dev_deps", True):
        cmd.append("--no-dev")
    # a call inside ** makes bandit warn about this line's marker even though it applies
    popen_options = _popen_kwargs(repo)
    subprocess.Popen(cmd, **popen_options)  # nosec B603  # fixed argv, no shell
    target = status.remote_sha[:8] if status.mode == MODE_GIT else status.latest_version
    _log.warning("self-update (%s) started: %s -> %s, log %s", status.mode, status.current_version, target, log_path)
    return log_path


def _detach_kwargs() -> dict:
    """Popen options that let the helper outlive the worker that starts it."""
    return _detach_kwargs_windows() if os.name == "nt" else _detach_kwargs_posix()


def _detach_kwargs_windows() -> dict:
    # Own process group, no console: survives the worker being replaced
    # and never receives the console's Ctrl+C.
    return {"creationflags": subprocess.CREATE_NEW_PROCESS_GROUP | subprocess.DETACHED_PROCESS}


def _detach_kwargs_posix() -> dict:
    return {"start_new_session": True}


def _source_args(status: UpdateStatus, stage: Path | None) -> list[str]:
    if status.mode == MODE_GIT:
        return ["--git", _git_exe(), "--from-sha", status.head_sha, "--to-sha", status.remote_sha]
    if stage is None:
        raise RuntimeError("a tarball update needs the unpacked stage from prepare()")
    return ["--stage", str(stage)]


# ---- last result ------------------------------------------------------------


@dataclass
class LastResult:
    status: str  # ok / rolled_back / failed / running / corrupt
    from_version: str = ""
    to_version: str = ""
    failed_step: str | None = None
    error: str | None = None
    log_path: str = ""
    finished_at: str | None = None
    seen: bool = False  # the admin page has already shown this outcome once


# Outcomes that need no further action: the page reports them once, then drops
# the banner. A failed rollback, a helper that died and an unreadable result
# file keep theirs until a later update replaces the record.
ONE_SHOT_RESULTS = frozenset({"ok", "rolled_back"})


def last_result(repo: Path | None = None) -> LastResult | None:
    path = logs_dir(repo) / self_update.STATUS_FILE
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
        return LastResult(
            status=str(data["status"]),
            from_version=str(data.get("from_version") or ""),
            to_version=str(data.get("to_version") or ""),
            failed_step=data.get("failed_step"),
            error=data.get("error"),
            log_path=str(data.get("log_path") or ""),
            finished_at=data.get("finished_at"),
            seen=bool(data.get("seen", False)),
        )
    except FileNotFoundError:
        return None
    except (OSError, ValueError, KeyError, TypeError) as exc:
        _log.error("corrupt %s: %s", path, exc)
        return LastResult(status="corrupt", error=str(exc), log_path=str(path))


def mark_result_seen(repo: Path | None = None) -> None:
    """Flag the last result as shown, so its banner appears only once. The
    next update's helper writes a fresh record without the flag. Failure is
    logged, not fatal: the banner just shows again on the next visit."""
    path = logs_dir(repo) / self_update.STATUS_FILE
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
        data["seen"] = True
        tmp = path.with_name(f"{path.name}.seen.tmp")
        tmp.write_text(json.dumps(data, indent=2), encoding="utf-8")
        os.replace(tmp, path)
    except (OSError, ValueError, TypeError):
        _log.exception("could not mark %s as seen; its banner will show again", path)
