#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/29 02:38:03.259907
Revised: 2026/12/28 03:01:16.876066

The prod VPS as seen by ``deploy-prod``: where things are, the shell command
for each step, and the real server reached with the system ``ssh``. Kept
apart from the deploy logic so tests drive that logic with a local fake.
"""

import json
import shlex
from pathlib import Path
from typing import Protocol

from .backup_remote import COMMAND_SECONDS, COPY_SECONDS, SSH_OPTS, CommandSpec, run_command
from .secret_key import MIN_SECRET_KEY_CHARS, PLACEHOLDER_SECRET_KEY_PREFIXES

PROJECT = "/opt/renar-backend"
BACKUP_DIR = "/root/renar-backups"
STAGE_ROOT = "/root/renar-deploy"
SERVICE = "renar-backend"
# The Rust server's, which took the Python one's place. It has its own updater.
RUST_SERVICE = "renar-server"
DATABASE = "renar"
APP_ROLE = "renar"
# Loopback probe: the certificate is for the public name, never 127.0.0.1.
HEALTH_URL = "https://127.0.0.1:8000/"
# The server's own state: never in a release archive and never replaced.
# The code backup leaves out what can be rebuilt or is too big (below), but
# keeps .env, .secrets and certs/, which the old code needs to start again.
KEPT = (".env", ".venv", ".local", ".cache", ".secrets", ".self-update", "media", "logs", "certs")
_BACKUP_EXCLUDES = " ".join(
    f"--exclude=./{name}" for name in (".venv", ".local", ".cache", ".self-update", "media", "logs")
)
_PSQL = f"runuser -u postgres -- psql -d {DATABASE} -XAtq -v ON_ERROR_STOP=1"
_UV = f"cd {PROJECT} && runuser -u {APP_ROLE} -- env HOME={PROJECT} {PROJECT}/.local/bin/uv"
# The server ends a step this much before this PC gives up on it, so a step
# that timed out here is no longer running there when the rollback starts.
REMOTE_MARGIN_SECONDS = 15


class DeployError(RuntimeError):
    """A deploy step failed; the message says which and why."""


class Remote(Protocol):
    def run(self, command: str, seconds: int = COMMAND_SECONDS) -> str: ...
    def upload(self, archive: Path, command: str) -> None: ...


class SshRemote:
    """The prod VPS, reached with the system ``ssh`` and the user's key."""

    def __init__(self, host: str):
        self.host = host

    def run(self, command: str, seconds: int = COMMAND_SECONDS) -> str:
        argv = ["ssh", *SSH_OPTS, self.host, bounded(command, seconds)]
        spec = CommandSpec(f"ssh {self.host} {command!r}", argv, seconds, DeployError)
        return run_command(spec).stdout

    def upload(self, archive: Path, command: str) -> None:
        """Send ``archive`` as the stdin of ``command`` on the server."""
        with archive.open("rb") as data:
            argv = ["ssh", *SSH_OPTS, self.host, bounded(command, COPY_SECONDS)]
            run_command(CommandSpec(f"uploading {archive.name}", argv, COPY_SECONDS, DeployError, data))


def bounded(command: str, seconds: int) -> str:
    """``command`` killed on the server (its whole process group) before
    this PC's own ``seconds`` run out: a local timeout alone would leave it
    running there, racing the rollback."""
    limit = max(seconds - REMOTE_MARGIN_SECONDS, 1)
    return f"timeout --kill-after=10 {limit} sh -c {shlex.quote(command)}"


def psql(sql: str) -> str:
    """Run ``sql`` in the prod database as postgres."""
    return f"{_PSQL} -c {shlex.quote(sql)}"


def psql_as_app(sql: str) -> str:
    """Run ``sql`` as the app's role, so ``current_user`` is the role that migrates."""
    return f"{_PSQL} -c {shlex.quote(f'SET ROLE {APP_ROLE}')} -c {shlex.quote(sql)}"


def health() -> str:
    return f"curl -sk --max-time 5 {HEALTH_URL}"


def rust_service_state() -> str:
    """The command that says whether the Rust server runs and whether it starts with the machine. It
    never fails: systemctl exits non-zero for a service that is off or that nobody knows."""
    return f"systemctl is-active {RUST_SERVICE}; systemctl is-enabled {RUST_SERVICE}; true"


def is_rust_server(states: str) -> bool:
    """Whether rust_service_state's answer is that of a machine the Rust server serves. One that is
    stopped for a moment, or being started, counts: its database is the Rust server's all the same."""
    return not {"active", "activating", "reloading", "enabled", "enabled-runtime"}.isdisjoint(states.split())


ENV_FILE = f"{PROJECT}/.env"
# Runs on prod: prints "<length> ok|placeholder" for the SECRET_KEY the server
# reads from its .env (the last definition wins, as in dotenv), or "missing".
# The key itself is never printed.
_KEY_SHAPE_SCRIPT = r"""
import re, sys
found = re.findall(r"^SECRET_KEY=(.*)$", open(sys.argv[1], encoding="utf-8").read(), re.M)
if not found:
    print("missing")
else:
    value = found[-1].strip("'\" \r")
    print(len(value), "placeholder" if value.startswith(tuple(sys.argv[2:])) else "ok")
"""


def secret_key_shape() -> str:
    """The command that reports SECRET_KEY's length and whether it is a placeholder."""
    args = " ".join(shlex.quote(arg) for arg in (ENV_FILE, *PLACEHOLDER_SECRET_KEY_PREFIXES))
    return f"python3 -c {shlex.quote(_KEY_SHAPE_SCRIPT)} {args}"


def secret_key_problem(shape: str) -> str | None:
    """Why the server would refuse to start with the key ``shape`` describes
    (secret_key_shape's answer), or None when the key passes main's rules."""
    if shape == "missing":
        return f"SECRET_KEY is missing from {ENV_FILE}"
    try:
        length, kind = shape.split()
        size = int(length)
    except ValueError:
        raise DeployError(f"prod's SECRET_KEY check answered {shape[:80]!r}, not a length and a kind") from None
    if kind == "placeholder":
        return f"SECRET_KEY in {ENV_FILE} starts with a placeholder prefix"
    if size < MIN_SECRET_KEY_CHARS:
        return f"SECRET_KEY in {ENV_FILE} is {size} characters, under {MIN_SECRET_KEY_CHARS}"
    return None


def version_of(answer: str) -> str:
    """The version ``GET /`` reports, or DeployError if it isn't the app."""
    try:
        version = json.loads(answer).get("version")
    except (ValueError, AttributeError):
        version = None
    if not isinstance(version, str):
        raise DeployError(f"GET / didn't answer with a version: {answer[:200]!r}")
    return version


# Newest deploy backups kept per kind (database dumps, code archives) on prod.
KEEP_DEPLOY_BACKUPS = 10


def _keep_newest(pattern: str) -> str:
    """Delete every file matching ``pattern`` beyond the newest KEEP_DEPLOY_BACKUPS."""
    return f"ls -1t {pattern} | tail -n +{KEEP_DEPLOY_BACKUPS + 1} | xargs -r rm -f --"


def dump_path(version: str, stamp: str) -> str:
    return f"{BACKUP_DIR}/renar-pre-{version}-{stamp}.dump"


def backup(version: str, stamp: str) -> tuple[str, str]:
    """The command that writes the database dump and the code backup, and the
    code backup's path (the rollback restores from it). The dump is listed with
    pg_restore before anything else runs, so a broken dump stops the deploy before
    the server is stopped; then the oldest backups beyond KEEP_DEPLOY_BACKUPS go."""
    dump = dump_path(version, stamp)
    code = f"{BACKUP_DIR}/code-pre-{version}-{stamp}.tgz"
    command = (
        f"umask 077 && mkdir -p {BACKUP_DIR} && runuser -u postgres -- pg_dump -F c -d {DATABASE} > {dump}"
        f" && pg_restore --list {dump} > /dev/null"
        f" && tar -czf {code} -C {PROJECT} {_BACKUP_EXCLUDES} ."
        f" && {_keep_newest(f'{BACKUP_DIR}/renar-pre-*.dump')}"
        f" && {_keep_newest(f'{BACKUP_DIR}/code-pre-*.tgz')}"
    )
    return command, code


def unpack(stage: str) -> str:
    return f"rm -rf {stage} && mkdir -p {stage} && tar -xf - -C {stage}"


def swap(stage: str, entries: list[str]) -> str:
    """Replace each top-level entry of the release, then give it all to the app."""
    moves = [f"rm -rf -- {PROJECT}/{e} && mv -- {stage}/{e} {PROJECT}/{e}" for e in map(shlex.quote, entries)]
    return " && ".join([*moves, f"chown -R {APP_ROLE}:{APP_ROLE} {PROJECT}"])


def restore(code_backup: str, entries: list[str]) -> str:
    """Put back the code the backup holds, dropping entries the release added."""
    removes = [f"rm -rf -- {PROJECT}/{shlex.quote(e)}" for e in entries]
    return " && ".join([*removes, f"tar -xzf {code_backup} -C {PROJECT}", f"chown -R {APP_ROLE}:{APP_ROLE} {PROJECT}"])


def sync() -> str:
    return f"{_UV} sync --no-dev --locked"


def alembic(*args: str) -> str:
    return " ".join([f"{_UV} run --no-dev --no-sync alembic", *map(shlex.quote, args)])


def systemctl(action: str) -> str:
    return f"systemctl {action} {SERVICE}"
