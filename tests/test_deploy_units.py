#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 08:54:00.092323
Revised: 2026/12/27 23:59:23.979242

The systemd units kept in scripts/deploy: the certificate renewal runs as
``renar``, and its one root step restarts the server only after a renewal
(the marker the deploy hook leaves), then removes the marker.
"""

import configparser
import shlex
import shutil
import subprocess
from pathlib import Path

import pytest

UNIT = Path(__file__).resolve().parents[1] / "scripts" / "deploy" / "certbot-renar.service"
FOLDER = "/var/lib/renar"
MARKER = f"{FOLDER}/certs/renewed"


def _service() -> configparser.SectionProxy:
    parser = configparser.ConfigParser(interpolation=None, strict=False)
    parser.optionxform = str  # systemd keys are case-sensitive
    parser.read_string(UNIT.read_text(encoding="utf-8"))
    return parser["Service"]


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
    assert script.startswith(f"if [ -e {MARKER} ]") and "systemctl restart renar-server" in script


def _run_restart_step(tmp_path: Path, renewed: bool) -> tuple[list[str], bool]:
    """Runs the step's script with the marker in ``tmp_path`` and a
    ``systemctl`` that only records how it was called."""
    marker = tmp_path / "renewed"
    if renewed:
        marker.touch()
    calls = tmp_path / "calls"
    script = shlex.split(_service()["ExecStartPost"][1:])[2].replace(MARKER, marker.as_posix())
    fake = f'systemctl() {{ echo "$*" >> "{calls.as_posix()}"; }}\n'
    result = subprocess.run([shutil.which("sh"), "-c", fake + script], capture_output=True, text=True, check=False)
    assert result.returncode == 0, result.stderr
    made = calls.read_text().splitlines() if calls.exists() else []
    return made, marker.exists()


@pytest.mark.skipif(shutil.which("sh") is None, reason="needs a POSIX sh")
def test_nothing_renewed_means_no_restart(tmp_path):
    assert _run_restart_step(tmp_path, renewed=False) == ([], False)


@pytest.mark.skipif(shutil.which("sh") is None, reason="needs a POSIX sh")
def test_a_renewal_restarts_once_and_clears_the_marker(tmp_path):
    assert _run_restart_step(tmp_path, renewed=True) == (["restart renar-server"], False)
