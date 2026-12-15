#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 02:41:33.645206
Revised: 2026/12/14 03:21:04.997306

What the wheel and the sdist ship: the test fakes (``_test_*.py`` in
``src/renar_backend``) run only from the dev checkout, so the wheel leaves them
out. The sdist is the signed release source, and a git-mode update
(git_release_check.py) refuses a tag holding a file under ``src/`` that the
signed tarball lacks, so the sdist must hold every tracked file of ``src/``,
fakes included. A real ``uv build`` runs here (about 12 s).
"""

import shutil
import subprocess
import tarfile
import zipfile
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parent.parent
PACKAGE = ROOT / "src" / "renar_backend"
FAKE_GLOB = "_test_*.py"


@pytest.fixture(scope="module")
def built(tmp_path_factory) -> Path:
    """The wheel and the sdist of the working tree, built once for the module."""
    uv = shutil.which("uv")
    assert uv, "uv must be on PATH to build the package for this test"
    out = tmp_path_factory.mktemp("build")
    subprocess.run([uv, "build", "--out-dir", str(out)], cwd=ROOT, check=True, capture_output=True, timeout=600)
    return out


def _wheel_names(built: Path) -> list[str]:
    (wheel,) = built.glob("*.whl")
    with zipfile.ZipFile(wheel) as archive:
        return archive.namelist()


def _sdist_names(built: Path) -> list[str]:
    (sdist,) = built.glob("*.tar.gz")
    with tarfile.open(sdist) as archive:
        return archive.getnames()


def test_the_fakes_exist_in_the_checkout():
    # guards the test below: an empty glob would make it pass for nothing
    assert {p.name for p in PACKAGE.glob(FAKE_GLOB)} >= {"_test_server.py", "_test_leftovers.py"}


def test_the_wheel_ships_the_package_but_no_test_fake(built):
    names = _wheel_names(built)
    assert "renar_backend/main.py" in names
    assert not [n for n in names if n.startswith("renar_backend/_test_")]


def test_the_sdist_holds_every_tracked_source_file_so_a_git_update_can_verify_its_tag(built):
    shipped = {n.split("/", 1)[1] for n in _sdist_names(built) if "/" in n}
    git = shutil.which("git")
    assert git, "git must be on PATH to list the tracked source files"
    listed = subprocess.run(
        [git, "ls-files", "src", "alembic"], cwd=ROOT, check=True, capture_output=True, text=True, timeout=60
    )
    # still on disk: a file deleted but not yet committed is in the index only
    tracked = {line for line in listed.stdout.splitlines() if line.endswith(".py") and (ROOT / line).is_file()}
    assert tracked, "git ls-files listed no source file"
    assert not sorted(tracked - shipped)
