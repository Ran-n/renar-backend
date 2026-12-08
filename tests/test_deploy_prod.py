#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/29 02:38:03.459843
Revised: 2026/12/02 14:51:01.185736

``deploy-prod``: the hand deploy that can't take prod down the way 0.25.0's
copy-pasted recipe did.

What this file pins down:

- Nothing on the server is replaced while it runs: stop comes before the
  swap, and sync, migrate and start follow in that order.
- A failed check, backup or upload stops with prod untouched (no stop).
- Objects the app's role doesn't own stop the deploy before the backup.
- A failure after the stop rolls back (downgrade only once the migration
  ran) and waits for the old version; a failed rollback exits 2.
- ``--check`` only reads; a bad tag never reaches prod.

The server is a fake that keeps the running version, answers ``GET /`` and
fails the steps a test names. The release and the shell commands are in
test_deploy_release.py.
"""

import json
import logging
import subprocess
import sys
from dataclasses import dataclass
from pathlib import Path

import pytest
from _deploy_repo import release_repo

from renar_backend import deploy_prod, deploy_remote
from renar_backend.deploy_prod import EXIT_DOWN, EXIT_OK, EXIT_UNCHANGED, Deployer
from renar_backend.deploy_release import Release
from renar_backend.deploy_remote import DeployError
from renar_backend.secret_key import PLACEHOLDER_SECRET_KEY_PREFIXES

pytestmark = pytest.mark.regression

_RELEASE = Release("v0.26.0", "0.26.0", Path("renar-backend-0.26.0.tar"), ["alembic", "src", "uv.lock"])


@dataclass
class ProdOptions:
    fail: dict[str, int] | None = None
    foreign: str = ""
    revision: str = "e9b27d5a1c48"
    secret: str = "43 ok"
    refused: tuple[str, ...] = ()


class FakeProd:
    """The VPS: ``running`` is what GET / reports (None while stopped)."""

    def __init__(self, **options):
        opts = ProdOptions(**options)
        self.fail = dict(opts.fail or {})  # command fragment -> how many times it fails
        self.foreign, self.revision = opts.foreign, opts.revision
        self.secret = opts.secret  # what prod's SECRET_KEY check answers: "<length> ok|placeholder", or "missing"
        self.refused = opts.refused  # refused command fragments; ("downgrade",) is the e8a69e2d19d3 INT32 refusal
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
        if "SET ROLE" in command:
            return self.foreign
        if "SECRET_KEY" in command:
            return self.secret
        if "downgrade" in command and "downgrade" in self.refused:
            raise DeployError("alembic: users.total_watch_minutes is above the INTEGER range; nothing was changed")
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


def _deploy(prod: FakeProd) -> int:
    clock = FakeClock()
    return Deployer(prod, _RELEASE, "SELECT 1", stamp="20261129-100000", sleep=clock.sleep, clock=clock).deploy()


# ---------- the order ----------


def test_a_deploy_stops_the_server_before_replacing_anything():
    prod = FakeProd()
    assert _deploy(prod) == EXIT_OK
    order = [
        "SET ROLE",
        "pg_dump",
        "upload",
        "systemctl stop",
        "mv --",
        "sync --no-dev",
        "upgrade head",
        "systemctl start",
    ]
    assert [prod.index(step) for step in order] == sorted(prod.index(step) for step in order)
    assert prod.running == "0.26.0"
    assert prod.log[-1] == "rm -rf /root/renar-deploy/0.26.0"  # the stage goes either way


def test_the_upload_lands_beside_the_project_not_in_it():
    prod = FakeProd()
    _deploy(prod)
    ((archive, command),) = prod.uploads
    assert archive == _RELEASE.archive
    stage = "/root/renar-deploy/0.26.0"
    assert command == f"rm -rf {stage} && mkdir -p {stage} && tar -xf - -C {stage}"


def test_the_new_server_gets_time_to_come_up():
    prod = FakeProd()
    prod._effect = _starting_slowly(prod)
    assert _deploy(prod) == EXIT_OK
    assert prod.log.count("curl -sk --max-time 5 https://127.0.0.1:8000/") == 5  # preflight + 3 refusals + the answer


def _starting_slowly(prod: FakeProd):
    real_effect = prod._effect

    def effect(command: str) -> str:
        out = real_effect(command)
        if "systemctl start" in command:
            prod.slow_start = 3
        return out

    return effect


# ---------- stops that change nothing ----------


@pytest.mark.parametrize(
    ("prod", "reason"),
    [
        (FakeProd(foreign="FUNCTION|public.f()|postgres"), "doesn't own"),
        (FakeProd(revision=""), "no migration revision"),
        (FakeProd(fail={"curl": 1}), "preflight: curl broke"),
        (FakeProd(fail={"pg_dump": 1}), "backup"),
        (FakeProd(fail={"upload": 1}), "upload"),
    ],
    ids=["foreign-objects", "no-revision", "not-answering", "backup", "upload"],
)
def test_a_failed_check_or_preparation_leaves_prod_running(prod, reason, caplog):
    with caplog.at_level(logging.ERROR):
        assert _deploy(prod) == EXIT_UNCHANGED
    assert not prod.ran("systemctl stop")
    assert prod.running == "0.25.0"
    assert reason in caplog.text


def test_foreign_objects_are_found_before_the_backup():
    prod = FakeProd(foreign="TYPE|public.mediatype|postgres")
    _deploy(prod)
    assert not prod.ran("pg_dump")


@pytest.mark.parametrize(
    ("running", "reason"),
    [("0.26.0", "already runs 0.26.0"), ("0.30.1", "already runs 0.30.1"), ("dev", "not one like 1.2.3")],
    ids=["same", "newer", "unparsable"],
)
def test_only_a_newer_release_replaces_prod(caplog, running, reason):
    """An older release's migrations don't know prod's revision: going back is a restore, not a deploy."""
    prod = FakeProd()
    prod.running = running
    with caplog.at_level(logging.ERROR):
        assert _deploy(prod) == EXIT_UNCHANGED
    assert reason in caplog.text
    assert not prod.ran("SET ROLE")


def test_long_commands_are_shortened_in_the_log(caplog):
    prod = FakeProd()
    long_query = "SELECT\n    " + "x, " * 200
    with caplog.at_level(logging.INFO):
        Deployer(prod, _RELEASE, long_query, stamp="s").preflight()
    line = next(r.getMessage() for r in caplog.records if "SET ROLE" in r.getMessage())
    assert line.endswith("chars)") and "\n" not in line and len(line) < 250


def test_a_server_answering_something_else_is_refused():
    prod = FakeProd()
    prod.run = lambda command, seconds=300: "<html>Bad gateway</html>"
    assert _deploy(prod) == EXIT_UNCHANGED


# ---------- rollbacks ----------


def test_a_failed_migration_puts_the_old_release_back():
    prod = FakeProd(fail={"upgrade head": 1})
    assert _deploy(prod) == EXIT_UNCHANGED
    assert prod.ran("alembic downgrade e9b27d5a1c48")  # a no-op: the failed upgrade was one transaction
    assert prod.index("tar -xzf /root/renar-backups/code-pre-0.26.0-20261129-100000.tgz") > prod.index("upgrade head")
    assert prod.running == "0.25.0"


def test_the_rollback_stops_the_new_code_before_downgrading():
    prod = FakeProd(fail={"upgrade head": 1})
    _deploy(prod)
    stops = [i for i, line in enumerate(prod.log) if "systemctl stop" in line]
    assert len(stops) == 2 and stops[1] < prod.index("alembic downgrade")


def test_ctrl_c_after_the_stop_rolls_back(caplog):
    prod = FakeProd()
    real_effect = prod._effect

    def interrupted(command):
        if "sync --no-dev" in command and prod.installed == "0.26.0":
            raise KeyboardInterrupt
        return real_effect(command)

    prod._effect = interrupted
    with caplog.at_level(logging.ERROR):
        assert _deploy(prod) == EXIT_UNCHANGED
    assert "interrupted" in caplog.text and prod.running == "0.25.0"
    assert prod.log[-1] == "rm -rf /root/renar-deploy/0.26.0"


def test_ctrl_c_during_the_rollback_says_prod_may_be_down(caplog):
    prod = FakeProd(fail={"upgrade head": 1})
    real_effect = prod._effect

    def interrupted(command):
        if "tar -xzf" in command:
            raise KeyboardInterrupt
        return real_effect(command)

    prod._effect = interrupted
    with caplog.at_level(logging.ERROR):
        assert _deploy(prod) == EXIT_DOWN
    assert "prod may be down" in caplog.text


def test_a_failed_sync_rolls_back_without_touching_the_schema():
    prod = FakeProd(fail={"sync --no-dev": 1})
    assert _deploy(prod) == EXIT_UNCHANGED
    assert not prod.ran("downgrade")
    assert prod.running == "0.25.0"


def test_a_new_release_that_never_answers_is_downgraded_and_replaced(caplog):
    prod = FakeProd()
    prod.never_starts = True
    with caplog.at_level(logging.ERROR):
        assert _deploy(prod) == EXIT_UNCHANGED
    assert prod.ran("alembic downgrade e9b27d5a1c48")
    assert prod.running == "0.25.0"
    assert "after 120 s" in caplog.text and "rolled back" in caplog.text


def test_a_release_reporting_the_wrong_version_is_rolled_back(caplog):
    prod = FakeProd()
    prod.never_starts = True
    real_effect = prod._effect

    def wrong_version(command):
        out = real_effect(command)
        if "systemctl start" in command and prod.installed == "0.26.0":
            prod.running = "0.25.9"
        return out

    prod._effect = wrong_version
    with caplog.at_level(logging.ERROR):
        assert _deploy(prod) == EXIT_UNCHANGED
    assert "prod reports 0.25.9, expected 0.26.0" in caplog.text


def test_a_failed_rollback_says_prod_may_be_down(caplog):
    prod = FakeProd(fail={"upgrade head": 1, "tar -xzf": 1})
    with caplog.at_level(logging.ERROR):
        assert _deploy(prod) == EXIT_DOWN
    assert "prod may be down" in caplog.text and "code-pre-0.26.0-20261129-100000.tgz" in caplog.text


def test_a_stage_that_won_t_go_is_reported_not_fatal(caplog):
    prod = FakeProd(fail={"rm -rf /root/renar-deploy/0.26.0": 2})  # the upload's own rm runs first
    prod.upload = lambda archive, command: None
    with caplog.at_level(logging.ERROR):
        assert _deploy(prod) == EXIT_OK
    assert "delete it by hand" in caplog.text


# ---------- the command ----------


@pytest.fixture
def repo(tmp_path: Path) -> Path:
    return release_repo(tmp_path)


@pytest.fixture
def offline(monkeypatch, repo):
    prod = FakeProd()
    monkeypatch.setattr(deploy_prod, "SshRemote", lambda host: prod)
    monkeypatch.setattr(deploy_prod, "ownership_sql", lambda _repo, _tag, _work: "SELECT 1")
    monkeypatch.setattr(deploy_prod.Deployer, "deploy", lambda self: 0 if self.release.version == "1.2.3" else 9)
    return prod


def test_check_only_reads(offline, repo):
    assert deploy_prod.main(["v1.2.3", "--repo", str(repo), "--check"]) == EXIT_OK
    assert not offline.ran("pg_dump") and not offline.ran("systemctl")


def test_without_check_it_deploys(offline, repo):
    assert deploy_prod.main(["v1.2.3", "--repo", str(repo)]) == EXIT_OK


def test_a_bad_tag_stops_before_reaching_prod(offline, repo):
    assert deploy_prod.main(["v7.7.7", "--repo", str(repo)]) == EXIT_UNCHANGED
    assert offline.log == []


def test_the_entry_point_exits_with_the_result(monkeypatch):
    monkeypatch.setattr(deploy_prod, "main", lambda: EXIT_DOWN)
    with pytest.raises(SystemExit) as exit_info:
        deploy_prod.run()
    assert exit_info.value.code == EXIT_DOWN


# ---------- prod's SECRET_KEY, checked before anything changes ----------


@pytest.mark.parametrize(
    ("secret", "reason"),
    [
        ("9 placeholder", "starts with a placeholder prefix"),
        ("12 ok", "is 12 characters, under 32"),
        ("missing", "is missing"),
    ],
    ids=["placeholder", "too-short", "missing"],
)
def test_a_secret_key_the_server_would_refuse_stops_the_deploy_first(secret, reason, caplog):
    prod = FakeProd(secret=secret)
    with caplog.at_level(logging.ERROR):
        assert _deploy(prod) == EXIT_UNCHANGED
    assert reason in caplog.text and "nothing was changed" in caplog.text
    assert not prod.ran("pg_dump") and not prod.ran("systemctl stop")
    assert prod.running == "0.25.0"


@pytest.mark.parametrize(
    ("shape", "problem"),
    [
        ("43 ok", None),
        ("32 ok", None),
        ("31 ok", "under 32"),
        ("40 placeholder", "placeholder"),
        ("missing", "missing"),
    ],
)
def test_the_secret_key_rules_are_applied_to_prods_answer(shape, problem):
    found = deploy_remote.secret_key_problem(shape)
    if problem is None:
        assert found is None
    else:
        assert found is not None and problem in found


def test_a_secret_key_answer_that_is_not_a_length_and_a_kind_is_refused():
    with pytest.raises(DeployError, match="not a length and a kind"):
        deploy_remote.secret_key_problem("a b c")


@pytest.mark.parametrize(
    ("env", "answer"),
    [
        ('SECRET_KEY="' + "k" * 40 + '"\r\n', "40 ok"),
        ("SECRET_KEY='" + "k" * 12 + "'\n", "12 ok"),
        ("SECRET_KEY=dev-only-" + "x" * 30 + "\n", "39 placeholder"),
        ("SECRET_KEY=old-short\nSECRET_KEY=" + "k" * 33 + "\n", "33 ok"),  # the last definition wins
        ("DEBUG=1\n", "missing"),
    ],
    ids=["quoted-crlf", "single-quoted", "placeholder", "last-wins", "absent"],
)
def test_the_prod_check_script_reports_length_and_kind_never_the_key(tmp_path, env, answer):
    """The one command that reads prod's .env, run locally on a copy of it."""
    env_file = tmp_path / ".env"
    env_file.write_bytes(env.encode())
    done = subprocess.run(
        [sys.executable, "-c", deploy_remote._KEY_SHAPE_SCRIPT, str(env_file), *PLACEHOLDER_SECRET_KEY_PREFIXES],
        capture_output=True,
        text=True,
        check=True,
    )
    assert done.stdout.strip() == answer
    assert "k" * 12 not in done.stdout and "dev-only" not in done.stdout


def test_the_secret_key_command_prints_only_the_shape():
    command = deploy_remote.secret_key_shape()
    assert command.startswith("python3 -c ") and deploy_remote.ENV_FILE in command
    assert "dev-only-" in command and "change-me" in command  # the prefixes come from secret_key.py


def test_a_downgrade_refused_for_a_too_big_total_says_what_to_do_by_hand(caplog):
    """The rollback can't go back to the old schema: prod stays stopped, and the
    message gives the exact steps that finish it (old code on the newer schema)."""
    prod = FakeProd(refused=("downgrade",))
    prod.never_starts = True
    with caplog.at_level(logging.ERROR):
        assert _deploy(prod) == EXIT_DOWN
    message = caplog.text
    assert "above 2147483647; nothing was changed, and the database stays on the newer schema" in message
    assert "tar -xzf /root/renar-backups/code-pre-0.26.0-20261129-100000.tgz" in message
    assert "systemctl start renar-backend" in message
    assert "GET / must report 0.25.0" in message
    assert prod.running is None and prod.installed == "0.26.0"  # nothing put back: it's the operator's step


def test_a_downgrade_failing_for_another_reason_is_reported_as_it_was(caplog):
    """Only the refusal gets the by-hand steps; any other downgrade failure stays
    the plain rollback failure: prod may be down, restore the backup by hand."""
    prod = FakeProd(fail={"downgrade": 1})
    prod.never_starts = True
    with caplog.at_level(logging.ERROR):
        assert _deploy(prod) == EXIT_DOWN
    assert "downgrade broke" in caplog.text and "prod may be down" in caplog.text
    assert "database downgrade refused" not in caplog.text


def test_an_unexpected_error_after_the_stop_rolls_back(caplog):
    """Regression: only DeployError and Ctrl+C started the rollback, so a
    UnicodeDecodeError mid-swap left prod stopped with the new code in place."""
    prod = FakeProd()
    real_run = prod.run

    def swap_fails(command, seconds=300):
        if "mv --" in command:
            raise UnicodeDecodeError("utf-8", b"\xff", 0, 1, "invalid start byte")
        return real_run(command, seconds)

    prod.run = swap_fails
    with caplog.at_level(logging.ERROR):
        assert _deploy(prod) == EXIT_UNCHANGED
    assert "rolling back" in caplog.text
    assert prod.running == "0.25.0"


def test_an_unexpected_error_after_the_stop_whose_rollback_fails_exits_2(caplog):
    prod = FakeProd(fail={"tar -xzf": 1})  # the restore of the old code fails too
    real_run = prod.run

    def swap_fails(command, seconds=300):
        if "mv --" in command:
            raise UnicodeDecodeError("utf-8", b"\xff", 0, 1, "invalid start byte")
        return real_run(command, seconds)

    prod.run = swap_fails
    with caplog.at_level(logging.ERROR):
        assert _deploy(prod) == EXIT_DOWN
    assert "prod may be down" in caplog.text


def test_a_dump_that_does_not_list_stops_the_deploy_before_the_server_stops():
    """Regression: a broken dump was only found after the stop, when the rollback
    needed it. pg_restore --list now runs before the stop and aborts the deploy."""
    prod = FakeProd(fail={"pg_restore --list": 1})
    assert _deploy(prod) == EXIT_UNCHANGED
    assert not any("systemctl stop" in command for command in prod.log)
