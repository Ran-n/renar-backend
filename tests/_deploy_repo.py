#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/29 02:38:03.663571
Revised: 2026/12/07 15:39:14.101783

A throwaway git repo with a tagged release, for the deploy-prod tests.
"""

import subprocess
from pathlib import Path

_PYPROJECT = """[project]
name = "x"
version = "1.2.3"
"""


def git(repo: Path, *args: str) -> None:
    subprocess.run(["git", *args], cwd=repo, check=True, capture_output=True)  # fixed argv, no shell


def commit(repo: Path, message: str) -> None:
    git(repo, "-c", "user.name=t", "-c", "user.email=t@example.com", "commit", "-qm", message)


def release_repo(tmp_path: Path) -> Path:
    """``repo/`` with src/app.py and a pyproject.toml at 1.2.3, tagged v1.2.3."""
    root = tmp_path / "repo"
    (root / "src").mkdir(parents=True)
    (root / "src" / "app.py").write_text("x = 1\n", encoding="utf-8")
    (root / "pyproject.toml").write_text(_PYPROJECT, encoding="utf-8")
    git(root, "init", "-q")
    git(root, "add", ".")
    commit(root, "x")
    git(root, "tag", "v1.2.3")
    return root
