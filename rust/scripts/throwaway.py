#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/25 13:46:52.485629
Revised: 2026/12/25 14:35:57.041489

Throwaway databases and a throwaway Python server, for the scripts that make the Rust server's fixtures.

Each run starts its own PostgreSQL server on a free port of 127.0.0.1, in a temporary folder that goes with it. The
installed server, a real .env and the network are never touched: every setting the Python server reads is given here.
"""

import contextlib
import os
import shutil
import socket
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request
from collections.abc import Generator
from dataclasses import dataclass
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
RUST = ROOT / "rust"
# Signs the tokens of the fixtures: a made-up value, never a real server's.
SIGNING_VALUE = "a-made-up-signing-value-for-tests-only"
_QUIET = {"stdin": subprocess.DEVNULL, "stdout": subprocess.DEVNULL, "stderr": subprocess.DEVNULL}
_START_LIMIT_S = 120
# The Python server's outside services, all off.
_SWITCHED_OFF = (
    "TMDB_API_KEY",
    "TVDB_API_KEY",
    "PROD_TURNSTILE_SITE_KEY",
    "PROD_TURNSTILE_SECRET_KEY",
    "DEV_TURNSTILE_SITE_KEY",
    "DEV_TURNSTILE_SECRET_KEY",
    "BREVO_API_KEY",
    "ADMIN_USERNAME",
    "ADMIN_PASSWORD_HASH",
    "ADMIN_PASSWORD",
    "ADMIN_TOTP_SECRET",
    "ADMIN_API_TOKEN",
    "CF_ACCESS_TEAM_DOMAIN",
    "CF_ACCESS_AUD",
)


def kept_header(path: Path) -> str:
    """The metadata header of an SQL file about to be written again, which `metadata` keeps, or nothing yet."""
    text = path.read_text(encoding="utf-8") if path.exists() else ""
    return text[: text.index("*/") + 2] + "\n\n" if text.startswith("/*") else ""


def free_port() -> int:
    with socket.socket() as probe:
        probe.bind(("127.0.0.1", 0))
        return probe.getsockname()[1]


def postgres_programs() -> Path:
    """The folder of the newest installed PostgreSQL's programs."""
    found = shutil.which("initdb")
    if found:
        return Path(found).parent
    installed = Path(os.environ.get("PROGRAMFILES", "/usr/lib")).glob("[Pp]ostgre[Ss][Qq][Ll]/17/bin")
    return next(installed)


@dataclass(frozen=True)
class Cluster:
    """A running throwaway PostgreSQL server."""

    port: int
    programs: Path

    def url(self, schema: str = "public") -> str:
        """The address of one schema, written the way the server's DATABASE_URL is."""
        return f"postgresql+psycopg://postgres@127.0.0.1:{self.port}/postgres?options=-csearch_path%3D{schema}"

    def sql(self, schema: str, script: str) -> str:
        """Run ``script`` with psql and return what it printed."""
        command = [
            str(self.programs / "psql"), "-h", "127.0.0.1", "-p", str(self.port), "-U", "postgres",
            "-v", "ON_ERROR_STOP=1", "-qAt",
        ]  # fmt: skip
        env = {**os.environ, "PGOPTIONS": f"-csearch_path={schema}", "PGCLIENTENCODING": "UTF8"}
        run = subprocess.run(command, input=script, env=env, capture_output=True, encoding="utf-8", check=False)
        if run.returncode:
            raise RuntimeError(run.stderr)
        return run.stdout


@contextlib.contextmanager
def cluster() -> Generator[Cluster]:
    """A PostgreSQL server of its own, stopped and deleted at the end."""
    programs, port = postgres_programs(), free_port()
    with tempfile.TemporaryDirectory(prefix="renar-rust-pg-", ignore_cleanup_errors=True) as folder:
        data = Path(folder) / "data"
        initdb = [str(programs / "initdb"), "-D", str(data), "-U", "postgres", "-A", "trust", "-E", "UTF8"]
        subprocess.run([*initdb, "--locale=C"], check=True, **_QUIET)
        control = [str(programs / "pg_ctl"), "-D", str(data), "-w"]
        options = f"-p {port} -c listen_addresses=127.0.0.1 -c fsync=off -c timezone=UTC"
        subprocess.run([*control, "-l", str(Path(folder) / "log"), "-o", options, "start"], check=True, **_QUIET)
        try:
            yield Cluster(port, programs)
        finally:
            subprocess.run([*control, "-m", "immediate", "stop"], check=False, **_QUIET)


def python_env(database_url: str, folder: Path) -> dict[str, str]:
    """Everything the Python server reads, given, so neither a .env nor the caller's shell counts."""
    return {
        **os.environ,
        **dict.fromkeys(_SWITCHED_OFF, ""),
        "DATABASE_URL": database_url,
        "SECRET_KEY": SIGNING_VALUE,
        "MEDIA_DIR": str(folder / "media"),
        "ADMIN_KEY_FILE": str(folder / "admin.key"),
        "ADMIN_PATH": "/admin",
        "PYTHONUTF8": "1",
    }


def migrate(db: Cluster, schema: str) -> None:
    """Make ``schema`` and bring it to alembic's head with today's migrations."""
    db.sql("public", f'CREATE SCHEMA IF NOT EXISTS "{schema}";')
    with tempfile.TemporaryDirectory() as folder:
        env = python_env(db.url(schema), Path(folder))
        command = [sys.executable, "-m", "alembic", "upgrade", "head"]
        subprocess.run(command, cwd=ROOT, env=env, check=True, **_QUIET)


def wait_until_up(server: subprocess.Popen, port: int, log: Path) -> None:
    deadline = time.monotonic() + _START_LIMIT_S
    while time.monotonic() < deadline:
        if server.poll() is not None:
            break
        with contextlib.suppress(urllib.error.URLError, OSError):
            urllib.request.urlopen(f"http://127.0.0.1:{port}/health", timeout=2)
            return
        time.sleep(0.2)
    raise RuntimeError(f"the server didn't start:\n{log.read_text(encoding='utf-8')}")


@contextlib.contextmanager
def python_server(env: dict[str, str], folder: Path) -> Generator[int]:
    """Today's server on a port of 127.0.0.1, its log in ``folder``; the port."""
    port, log = free_port(), folder / "python.log"
    command = [sys.executable, str(Path(__file__).with_name("serve_python.py")), str(port)]
    with log.open("w", encoding="utf-8") as output:
        server = subprocess.Popen(command, cwd=folder, env=env, stdout=output, stderr=subprocess.STDOUT)
        try:
            wait_until_up(server, port, log)
            yield port
        finally:
            server.terminate()
            server.wait()
