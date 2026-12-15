#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/29 02:38:03.564162
Revised: 2026/12/14 03:00:18.505889

``deploy-prod``'s release side (real ``git`` on a throwaway repo).

- Only a tagged release whose pyproject.toml carries the tag's version is
  sent, and never one holding the server's own files.
- The ownership query is the tag's own alembic preflight, asked as the
  app's role.
- git that hangs or is missing is a DeployError, never a traceback.
"""

import shutil
import subprocess
import tarfile
from pathlib import Path

import pytest
from _deploy_repo import commit, git, release_repo

from renar_backend import deploy_prod, deploy_release
from renar_backend.deploy_release import ownership_sql, prepare, top_level_entries
from renar_backend.deploy_remote import DeployError

pytestmark = pytest.mark.regression

_ROOT = Path(__file__).resolve().parent.parent


@pytest.fixture
def repo(tmp_path: Path) -> Path:
    return release_repo(tmp_path)


def test_a_tag_becomes_an_archive_of_its_files(repo, tmp_path):
    release = prepare(repo, "v1.2.3", tmp_path)
    assert (release.version, release.entries) == ("1.2.3", ["pyproject.toml", "src"])
    assert release.archive.name == "renar-backend-1.2.3.tar" and release.archive.exists()


@pytest.mark.parametrize(("tag", "reason"), [("1.2.3", "isn't a release tag"), ("v9.9.9", "rev-parse")])
def test_only_an_existing_release_tag_is_deployed(repo, tmp_path, tag, reason):
    with pytest.raises(DeployError, match=reason):
        prepare(repo, tag, tmp_path)


@pytest.mark.parametrize("pyproject", ["not = [toml", "[tool.x]\n"], ids=["broken", "no-version"])
def test_a_tag_without_a_readable_version_is_refused(tmp_path, pyproject):
    repo = release_repo(tmp_path)
    (repo / "pyproject.toml").write_text(pyproject, encoding="utf-8")
    git(repo, "add", ".")
    commit(repo, "y")
    git(repo, "tag", "v1.2.5")
    with pytest.raises(DeployError, match="no readable version"):
        prepare(repo, "v1.2.5", tmp_path)


def test_a_tag_with_another_version_inside_is_refused(repo, tmp_path):
    git(repo, "tag", "v1.2.4")
    with pytest.raises(DeployError, match="says version 1.2.3"):
        prepare(repo, "v1.2.4", tmp_path)


@pytest.mark.parametrize("name", [".env", "media", ".venv", "../escape"])
def test_an_archive_holding_the_server_s_own_files_is_refused(tmp_path, name):
    archive = tmp_path / "a.tar"
    with tarfile.open(archive, "w") as tar:
        tar.addfile(tarfile.TarInfo("src"))
        tar.addfile(tarfile.TarInfo(f"{name}/x" if name != ".env" else name))
    with pytest.raises(DeployError, match="never replace"):
        top_level_entries(archive)


def test_the_ownership_query_is_the_tag_s_own_asked_as_the_app(repo, tmp_path):
    (repo / "alembic").mkdir()
    shutil.copy(_ROOT / "alembic" / "preflight.py", repo / "alembic" / "preflight.py")
    git(repo, "add", ".")
    commit(repo, "preflight")
    git(repo, "tag", "v1.2.6")
    (repo / "alembic" / "preflight.py").write_text("FOREIGN_OBJECTS_SQL = 'checkout {owner}'\n", encoding="utf-8")
    sql = ownership_sql(repo, "v1.2.6", tmp_path)
    assert "WHERE o.owner <> current_user" in sql


def test_a_tag_without_the_preflight_is_refused(repo, tmp_path):
    with pytest.raises(DeployError, match="alembic/preflight.py"):
        ownership_sql(repo, "v1.2.3", tmp_path)


def test_git_that_hangs_or_is_missing_is_a_deploy_error(monkeypatch, tmp_path):
    def hang(argv, **kwargs):
        raise subprocess.TimeoutExpired(argv, kwargs["timeout"])

    monkeypatch.setattr(deploy_release.subprocess, "run", hang)
    with pytest.raises(DeployError, match="gave no answer"):
        prepare(tmp_path, "v1.2.3", tmp_path)

    def missing(argv, **_k):
        raise FileNotFoundError("git")

    monkeypatch.setattr(deploy_release.subprocess, "run", missing)
    with pytest.raises(DeployError, match="couldn't start"):
        prepare(tmp_path, "v1.2.3", tmp_path)


def _tag_with_preflight(repo: Path, tag: str, preflight: str) -> None:
    """Commit ``preflight`` as the tag's alembic/preflight.py, at the tag's own version."""
    version = tag.removeprefix("v")
    (repo / "pyproject.toml").write_text(f'[project]\nname = "x"\nversion = "{version}"\n', encoding="utf-8")
    (repo / "alembic").mkdir(exist_ok=True)
    (repo / "alembic" / "preflight.py").write_text(preflight, encoding="utf-8")
    git(repo, "add", ".")
    commit(repo, f"preflight for {tag}")
    git(repo, "tag", tag)


@pytest.mark.parametrize(
    "preflight",
    ["def broken(:\n", "OTHER = 1\n", "FOREIGN_OBJECTS_SQL = 'x {nope}'\n"],
    ids=["syntax-error", "no-query", "bad-format"],
)
def test_a_preflight_that_cannot_run_is_a_deploy_error(repo, tmp_path, preflight):
    _tag_with_preflight(repo, "v1.2.9", preflight)
    with pytest.raises(DeployError, match="can't give the ownership query"):
        ownership_sql(repo, "v1.2.9", tmp_path)


def test_a_broken_preflight_stops_deploy_prod_cleanly(repo, tmp_path):
    _tag_with_preflight(repo, "v1.2.9", "def broken(:\n")
    assert deploy_prod.main(["v1.2.9", "--repo", str(repo), "--check"]) == deploy_prod.EXIT_UNCHANGED


def test_an_unreadable_archive_is_a_deploy_error(tmp_path):
    archive = tmp_path / "bad.tar"
    archive.write_bytes(b"not a tar at all")
    with pytest.raises(DeployError, match="can't be read"):
        top_level_entries(archive)
