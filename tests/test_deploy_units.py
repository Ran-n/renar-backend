#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 08:54:00.092323
Revised: 2026/12/28 09:32:43.483410

The systemd units kept in scripts/deploy: the certificate renewal runs as
``renar``, and its one root step restarts the server only after a renewal
(the marker the deploy hook leaves), then removes the marker. One that is
stopped stays so. A timer starts
it every night. The command ``renar`` hands an update to its unit.
"""

import configparser
import os
import shlex
import shutil
import subprocess
from pathlib import Path

import pytest

DEPLOY = Path(__file__).resolve().parents[1] / "scripts" / "deploy"
UNIT = DEPLOY / "certbot-renar.service"
COMMAND = DEPLOY / "server" / "renar"
JOURNAL = "/var/lib/renar-update/journal.json"
FOLDER = "/var/lib/renar"
MARKER = f"{FOLDER}/certs/renewed"


def _unit(path: Path) -> configparser.ConfigParser:
    parser = configparser.ConfigParser(interpolation=None, strict=False)
    parser.optionxform = str  # systemd keys are case-sensitive
    parser.read_string(path.read_text(encoding="utf-8"))
    return parser


def _service() -> configparser.SectionProxy:
    return _unit(UNIT)["Service"]


def test_the_renewal_runs_as_renar():
    service = _service()
    assert (service["User"], service["Type"]) == ("renar", "oneshot")


def test_it_works_where_the_rust_server_reads():
    assert _service()["WorkingDirectory"] == FOLDER
    argv = shlex.split(_service()["ExecStart"])
    assert argv[argv.index("--config-dir") + 1] == f"{FOLDER}/certs/certbot-config"
    assert "renar-backend" not in UNIT.read_text(encoding="utf-8")


def test_only_a_renewal_leaves_the_marker():
    argv = shlex.split(_service()["ExecStart"])
    assert argv[1] == "renew"
    assert argv[argv.index("--deploy-hook") + 1] == f"touch {MARKER}"


def test_the_restart_step_runs_as_root_and_only_with_the_marker():
    post = _service()["ExecStartPost"]
    assert post.startswith("+/bin/sh -c ")
    script = shlex.split(post[1:])[2]
    assert script.startswith(f"if [ -e {MARKER} ]") and "systemctl try-restart renar-server" in script


# As systemctl(1) has it: `restart` starts a server that is stopped, `try-restart` leaves it alone. Of one that is
# activating the manual says nothing; systemd restarts it (job_type_collapse in its job.c).
SYSTEMCTL = """
systemctl() {
    case "$1 $STATE" in
    restart\\ * | try-restart\\ active | try-restart\\ activating) echo "started $2" >>"$CALLS" ;;
    try-restart\\ *) ;;
    *) return 1 ;;
    esac
}
"""


def _run_restart_step(tmp_path: Path, renewed: bool, state: str = "active") -> tuple[list[str], bool]:
    """Runs the step's script with the marker in ``tmp_path`` and a ``systemctl`` that only records
    whether it starts the server, which is in ``state``. What it started, and whether the marker stays."""
    marker = tmp_path / "renewed"
    if renewed:
        marker.touch()
    calls = tmp_path / "calls"
    script = shlex.split(_service()["ExecStartPost"][1:])[2].replace(MARKER, marker.as_posix())
    argv = [shutil.which("sh"), "-c", SYSTEMCTL + script]
    env = os.environ | {"STATE": state, "CALLS": calls.as_posix()}
    result = subprocess.run(argv, capture_output=True, text=True, check=False, env=env, timeout=60)
    assert result.returncode == 0, result.stderr
    made = calls.read_text().splitlines() if calls.exists() else []
    return made, marker.exists()


@pytest.mark.skipif(shutil.which("sh") is None, reason="needs a POSIX sh")
def test_nothing_renewed_means_no_restart(tmp_path):
    assert _run_restart_step(tmp_path, renewed=False) == ([], False)


@pytest.mark.skipif(shutil.which("sh") is None, reason="needs a POSIX sh")
@pytest.mark.parametrize("state", ["active", "activating"])
def test_a_renewal_restarts_once_and_clears_the_marker(tmp_path, state):
    assert _run_restart_step(tmp_path, renewed=True, state=state) == (["started renar-server"], False)


@pytest.mark.skipif(shutil.which("sh") is None, reason="needs a POSIX sh")
@pytest.mark.parametrize("state", ["inactive", "deactivating", "failed"])
def test_a_renewal_leaves_a_server_stopped_that_an_update_stopped(tmp_path, state):
    assert _run_restart_step(tmp_path, renewed=True, state=state) == ([], False)


def test_no_unit_and_no_script_starts_the_server():
    """Only the updater does, and a person: what is said to them stands in comments."""
    calls = [
        (file.name, line.strip())
        for folder in (DEPLOY, DEPLOY.parent / "backup")
        for file in sorted(folder.rglob("*"))
        if file.is_file()
        for line in file.read_text(encoding="utf-8").splitlines()
        if "systemctl" in line and not line.startswith("#")
    ]
    assert [(name, line) for name, line in calls if "try-restart renar-server" not in line] == [
        ("renar", 'systemctl start "$1" || ended=$?'),
        ("renar", "systemctl reset-failed renar-update-recover.service 2>/dev/null || true"),
    ]


def test_a_timer_renews_every_night_also_after_a_night_off():
    timer = _unit(DEPLOY / "certbot-renar.timer")
    # A timer without Unit= starts the service of its own name.
    assert "Unit" not in timer["Timer"]
    assert timer["Timer"]["OnCalendar"].startswith("*-*-* ")
    assert timer["Timer"]["Persistent"] == "true"
    assert timer["Install"]["WantedBy"] == "timers.target"


# ---------- the command `renar` ----------


def _run_command(tmp_path: Path, *arguments: str, journal: bool = False) -> tuple[list[str], str]:
    """Runs the command with programs of systemd's that only record how they were called, and with
    the updater's journal in ``tmp_path``. What was called, and what it printed."""
    calls, file = tmp_path / "calls", tmp_path / "journal.json"
    if journal:
        file.touch()
    script = COMMAND.read_text(encoding="utf-8").replace(JOURNAL, file.as_posix())
    script = script.replace("exec systemd-run", "systemd-run")  # `exec` looks for a program, never for a function
    fakes = "".join(
        f'{name}() {{ echo "{name} $*" >> "{calls.as_posix()}"; }}\n'
        for name in ("systemctl", "journalctl", "systemd-run")
    )
    # Read by bash, because a POSIX sh takes no function with a dash in its name.
    argv = [shutil.which("bash"), "-c", fakes + script, "renar", *arguments]
    result = subprocess.run(argv, capture_output=True, text=True, check=False)
    assert result.returncode == 0, result.stderr
    return (calls.read_text().splitlines() if calls.exists() else []), result.stdout


@pytest.mark.skipif(shutil.which("bash") is None, reason="needs bash")
def test_an_update_and_its_recovery_run_in_their_units(tmp_path):
    called, _ = _run_command(tmp_path, "update")
    assert called[0] == "systemctl start renar-update.service"
    (tmp_path / "calls").unlink()
    called, _ = _run_command(tmp_path, "update", "--recover", journal=True)
    assert called[:2] == [
        "systemctl reset-failed renar-update-recover.service",
        "systemctl start renar-update-recover.service",
    ]
    assert called[2].startswith("journalctl --unit renar-update-recover.service ")


@pytest.mark.skipif(shutil.which("bash") is None, reason="needs bash")
def test_without_an_update_that_was_cut_off_nothing_is_started(tmp_path):
    assert _run_command(tmp_path, "update", "--recover") == ([], "no update was cut off\n")


@pytest.mark.skipif(shutil.which("bash") is None, reason="needs bash")
def test_any_other_command_runs_as_the_servers_account(tmp_path):
    (called,), _ = _run_command(tmp_path, "user-list", "--unused")
    assert called.startswith("systemd-run ") and "--uid=renar" in called
    assert called.endswith("-- /opt/renar/renar-server user-list --unused")
