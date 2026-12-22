#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/08/18 17:25:23.777389
Revised: 2026/12/22 18:59:17.820511

SAST (bandit) and dependency vulnerability (pip-audit) scans, run as real
pytest tests rather than a separate CI step — a developer sees the failure
the same way any other test failure shows up, and it's part of the same
`pytest -m security` a reviewer would run before a release.

Known false positives are suppressed project-wide via [tool.bandit] in
pyproject.toml, not inline — see that section's comment for why (bandit
attributes db_triggers.py's one finding to an f-string's opening line,
where a trailing comment would corrupt the SQL literal it opens). Both
tests fail loudly on genuinely new findings, in either category.

A vulnerability with no fixed release yet, in code Renar never calls, is
allowed by id in _UNFIXED_UNREACHABLE with the reason; it fails again the
moment a fixed version appears, so the dependency gets upgraded then.

pip-audit needs network access (queries the OSV/PyPI vulnerability
database) — see the `security` marker's exclusion from addopts.
"""

import json
import subprocess
import sys
from pathlib import Path

import pytest

pytestmark = pytest.mark.security

_ROOT = Path(__file__).resolve().parents[1]

# id -> why Renar can't reach it. Allowed only while no fixed version exists.
_UNFIXED_UNREACHABLE = {
    # Pillow 13.0.0: ImageMath divide/modulo by -1 on an untrusted mode-I image
    # crashes. Renar never calls ImageMath (2026-12-22).
    "CVE-2026-137940": "ImageMath is never used",
}


def _blocking(vulns: list[dict]) -> list[dict]:
    """The vulnerabilities that fail the scan: all but an allowed unfixed one."""
    return [v for v in vulns if v["id"] not in _UNFIXED_UNREACHABLE or v.get("fix_versions")]


def test_an_allowed_vulnerability_blocks_again_once_fixed():
    allowed = next(iter(_UNFIXED_UNREACHABLE))
    assert _blocking([{"id": allowed, "fix_versions": []}]) == []
    assert _blocking([{"id": allowed, "fix_versions": ["13.0.1"]}]) != []
    assert _blocking([{"id": "CVE-0000-0", "fix_versions": []}]) != []


def test_bandit_finds_no_issues():
    result = subprocess.run(
        [
            sys.executable,
            "-m",
            "bandit",
            "-q",
            "-c",
            str(_ROOT / "pyproject.toml"),
            "-r",
            str(_ROOT / "src"),
            "-f",
            "json",
        ],
        capture_output=True,
        text=True,
    )
    if not result.stdout:
        pytest.fail(f"bandit produced no output (exit {result.returncode}):\n{result.stderr}")
    issues = json.loads(result.stdout)["results"]
    assert not issues, "bandit found issues:\n" + "\n".join(
        f"{i['test_id']} {i['issue_severity']} {i['filename']}:{i['line_number']} — {i['issue_text']}" for i in issues
    )


def test_pip_audit_finds_no_known_vulnerabilities():
    result = subprocess.run(
        [sys.executable, "-m", "pip_audit", "--skip-editable", "-f", "json"],
        cwd=_ROOT,
        capture_output=True,
        text=True,
    )
    if not result.stdout:
        pytest.fail(f"pip-audit produced no output (exit {result.returncode}):\n{result.stderr}")
    dependencies = json.loads(result.stdout)["dependencies"]
    vulnerable = [(dep, _blocking(dep.get("vulns", []))) for dep in dependencies]
    vulnerable = [(dep, vulns) for dep, vulns in vulnerable if vulns]
    assert not vulnerable, "pip-audit found known vulnerabilities:\n" + "\n".join(
        f"{dep['name']} {dep['version']}: {[v['id'] for v in vulns]}" for dep, vulns in vulnerable
    )
