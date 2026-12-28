#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/08 23:29:01.541796
Revised: 2026/12/28 03:01:18.130076

A fake prod server for the deploy-prod tests (test_deploy_prod.py): it keeps
the running version, answers ``GET /`` and fails the steps a test names, plus
a clock that sleeps without waiting.
"""

import json
from dataclasses import dataclass
from pathlib import Path

from renar_backend.deploy_prod import Deployer
from renar_backend.deploy_release import Release
from renar_backend.deploy_remote import DeployError

RELEASE = Release("v0.26.0", "0.26.0", Path("renar-backend-0.26.0.tar"), ["alembic", "src", "uv.lock"])


@dataclass
class ProdOptions:
    fail: dict[str, int] | None = None
    foreign: str = ""
    revision: str = "e9b27d5a1c48"
    secret: str = "43 ok"
    refused: tuple[str, ...] = ()
    rust: str = "inactive\nnot-found\n"


class FakeProd:
    """The VPS: ``running`` is what GET / reports (None while stopped)."""

    def __init__(self, **options):
        opts = ProdOptions(**options)
        self.fail = dict(opts.fail or {})  # command fragment -> how many times it fails
        self.foreign, self.revision = opts.foreign, opts.revision
        self.secret = opts.secret  # what prod's SECRET_KEY check answers: "<length> ok|placeholder", or "missing"
        # refused command fragments: ("downgrade",) is the e8a69e2d19d3 INT32 refusal,
        # ("irreversible",) a revision with no way back
        self.refused = opts.refused
        self.rust = opts.rust  # what systemd says of the Rust server: whether it runs, whether it starts by itself
        self.running: str | None = "0.25.0"
        self.installed = "0.25.0"
        self.never_starts = False
        self.slow_start = 0  # GET / refusals after a start before the server answers
        self.log: list[str] = []
        self.uploads: list[tuple[Path, str]] = []

    def _maybe_fail(self, command: str) -> None:
        for fragment, times in self.fail.items():
            if fragment in command and times:
                self.fail[fragment] = times - 1
                raise DeployError(f"{fragment} broke")

    def run(self, command: str, seconds: int = 300) -> str:
        self.log.append(command)
        self._maybe_fail(command)
        if command.startswith("curl"):
            if self.running is None or self.slow_start:
                self.slow_start = max(0, self.slow_start - 1) if self.running else 0
                raise DeployError("connection refused")
            return json.dumps({"version": self.running})
        return self._effect(command)

    def _effect(self, command: str) -> str:
        if "is-active renar-server" in command:
            return self.rust
        if "SET ROLE" in command:
            return self.foreign
        if "SECRET_KEY" in command:
            return self.secret
        if "downgrade" in command and "downgrade" in self.refused:
            raise DeployError("alembic: users.total_watch_minutes is above the INTEGER range; nothing was changed")
        if "downgrade" in command and "irreversible" in self.refused:
            raise DeployError("alembic: 148493887b66 cannot be reversed: Postgres can't drop enum values.")
        if "alembic_version" in command:
            return f"{self.revision}\n"
        self._service_effect(command)
        return ""

    def _service_effect(self, command: str) -> None:
        if "mv --" in command:
            self.installed = "0.26.0"
            return
        if "tar -xzf" in command:
            self.installed = "0.25.0"
            return
        if "systemctl stop" in command:
            self.running = None
            return
        if "systemctl start" in command and not (self.never_starts and self.installed == "0.26.0"):
            self.running = self.installed

    def ran(self, fragment: str) -> bool:
        return any(fragment in command for command in self.log)

    def index(self, fragment: str) -> int:
        return next(i for i, command in enumerate(self.log) if fragment in command)

    def upload(self, archive: Path, command: str) -> None:
        self.uploads.append((archive, command))
        self.log.append(f"upload {archive.name}")
        self._maybe_fail(f"upload {archive.name}")


class FakeClock:
    def __init__(self):
        self.now = 0.0

    def __call__(self) -> float:
        return self.now

    def sleep(self, seconds: float) -> None:
        self.now += seconds


def run_deploy(prod: FakeProd) -> int:
    clock = FakeClock()
    return Deployer(prod, RELEASE, "SELECT 1", stamp="20261129-100000", sleep=clock.sleep, clock=clock).deploy()
