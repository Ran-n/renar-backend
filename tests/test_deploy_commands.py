#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/29 15:13:07.503147
Revised: 2026/12/08 22:21:53.817374

The shell commands ``deploy-prod`` runs on prod, and the ssh that runs them.

Each step's command does what the deploy relies on: the backup keeps
``.env``, the swap hands everything to the app, ssh goes through the alias,
and every step ends on the server before this PC stops waiting for it.
"""

import os
import shlex
import subprocess
import sys

import pytest

from renar_backend import backup_remote
from renar_backend import deploy_remote as cmd
from renar_backend.deploy_remote import DeployError, SshRemote

pytestmark = pytest.mark.regression


def test_psql_runs_the_query_as_the_app_role():
    argv = shlex.split(cmd.psql_as_app("SELECT 'x' FROM t"))
    assert argv[:4] == ["runuser", "-u", "postgres", "--"]
    assert argv[-4:] == ["-c", "SET ROLE renar", "-c", "SELECT 'x' FROM t"]
    assert "SET ROLE" not in cmd.psql("SELECT 1")


def test_the_code_backup_keeps_env_and_certs_but_not_the_venv_or_images():
    command, code = cmd.backup("0.26.0", "s")
    assert code == "/root/renar-backups/code-pre-0.26.0-s.tgz"
    assert command.startswith("umask 077 && ")
    for left_out in (".venv", ".local", "media", "logs", ".self-update", ".cache"):
        assert f"--exclude=./{left_out} " in command
    assert "--exclude=./.env" not in command and "--exclude=./certs" not in command


def test_the_swap_moves_each_entry_and_hands_it_to_the_app():
    command = cmd.swap("/root/renar-deploy/1.0.0", ["src", "uv.lock"])
    assert command == (
        "rm -rf -- /opt/renar-backend/src && mv -- /root/renar-deploy/1.0.0/src /opt/renar-backend/src"
        " && rm -rf -- /opt/renar-backend/uv.lock && mv -- /root/renar-deploy/1.0.0/uv.lock /opt/renar-backend/uv.lock"
        " && chown -R renar:renar /opt/renar-backend"
    )


def test_the_restore_drops_what_the_release_added():
    command = cmd.restore("/root/renar-backups/c.tgz", ["new-dir"])
    assert command.startswith("rm -rf -- /opt/renar-backend/new-dir && tar -xzf /root/renar-backups/c.tgz -C ")


def test_alembic_runs_as_the_app_role_without_dev_packages():
    assert cmd.alembic("downgrade", "abc") == (
        "cd /opt/renar-backend && runuser -u renar -- env HOME=/opt/renar-backend "
        "/opt/renar-backend/.local/bin/uv run --no-dev --no-sync alembic downgrade abc"
    )


@pytest.mark.parametrize("answer", ["", "[]", '{"version": 3}', "not json"])
def test_an_answer_without_a_version_is_an_error(answer):
    with pytest.raises(DeployError, match="didn't answer with a version"):
        cmd.version_of(answer)


def test_ssh_runs_and_uploads_through_the_alias(monkeypatch, tmp_path):
    calls = []

    def fake_run(argv, **kwargs):
        calls.append((argv, kwargs["stdin"]))
        return subprocess.CompletedProcess(argv, 0, "out", "")

    monkeypatch.setattr(backup_remote.subprocess, "run", fake_run)
    archive = tmp_path / "r.tar"
    archive.write_bytes(b"x")
    assert SshRemote("renar-prod").run("true") == "out"
    SshRemote("renar-prod").upload(archive, "cat")
    (first, stdin_first), (second, stdin_second) = calls
    assert first[-2:] == ["renar-prod", cmd.bounded("true", backup_remote.COMMAND_SECONDS)]
    assert stdin_first is subprocess.DEVNULL
    assert second[-2:] == ["renar-prod", cmd.bounded("cat", backup_remote.COPY_SECONDS)]
    assert stdin_second.name == str(archive)


def test_a_step_ends_on_the_server_before_this_pc_stops_waiting():
    argv = shlex.split(cmd.bounded("a && b > 'c d'", 300))
    assert argv[:4] == ["timeout", "--kill-after=10", "285", "sh"]
    assert argv[4:] == ["-c", "a && b > 'c d'"]
    assert int(argv[2]) + 10 < 300
    assert shlex.split(cmd.bounded("x", 5))[2] == "1"


def test_ssh_that_can_t_start_is_a_deploy_error(monkeypatch):
    def missing(argv, **_k):
        raise FileNotFoundError("ssh")

    monkeypatch.setattr(backup_remote.subprocess, "run", missing)
    with pytest.raises(DeployError, match="couldn't start"):
        SshRemote("renar-prod").run("true")


def test_a_failed_ssh_is_a_deploy_error(monkeypatch):
    monkeypatch.setattr(
        backup_remote.subprocess,
        "run",
        lambda argv, **_k: subprocess.CompletedProcess(argv, 255, "", "refused"),
    )
    with pytest.raises(DeployError, match="refused"):
        SshRemote("renar-prod").run("true")


def test_a_stray_byte_in_the_output_is_replaced_not_a_crash():
    """Regression: the output was decoded strictly, so a non-UTF-8 byte on stderr
    raised UnicodeDecodeError past DeployError, and the deploy skipped its rollback.
    Undecodable bytes are replaced; the failure is still reported as a DeployError."""
    script = "import sys; sys.stderr.buffer.write(b'boom \\xff here'); sys.exit(3)"
    spec = backup_remote.CommandSpec("probe", [sys.executable, "-c", script], 30, DeployError)
    with pytest.raises(DeployError, match="boom") as exc:
        backup_remote.run_command(spec)
    assert "probe failed (3)" in str(exc.value)


def test_the_backup_lists_the_dump_before_the_code_archive_and_prunes_after():
    """The dump is checked with pg_restore --list between its own creation and the
    code archive, so a broken dump stops the deploy before the server is stopped."""
    command, _ = cmd.backup("0.26.0", "s")
    assert command.index("pg_dump") < command.index("pg_restore --list") < command.index("tar -czf")
    assert command.index("tar -czf") < command.index("tail -n +11")
    assert cmd.KEEP_DEPLOY_BACKUPS == 10


@pytest.mark.skipif(sys.platform == "win32", reason="runs the POSIX shell the server uses")
def test_pruning_keeps_the_newest_backups_and_deletes_the_rest(tmp_path):
    for index in range(12):
        path = tmp_path / f"renar-pre-{index:02d}.dump"
        path.write_text("dump", encoding="utf-8")
        os.utime(path, (1_000_000 + index, 1_000_000 + index))  # index 11 is the newest
    subprocess.run(["sh", "-c", cmd._keep_newest(f"{tmp_path}/renar-pre-*.dump")], check=True)
    kept = sorted(path.name for path in tmp_path.iterdir())
    assert kept == [f"renar-pre-{index:02d}.dump" for index in range(2, 12)]
