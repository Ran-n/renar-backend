#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/29 02:38:03.157640
Revised: 2026/12/14 03:00:17.276972

The release side of ``deploy-prod``, on this PC: the tag is checked and
archived with ``git archive``, so only committed, tagged files reach prod and
none of the server's own (``.env``, ``media/``, ``.venv/``...) can be in it.
"""

import importlib.util
import re
import subprocess  # nosec B404  # fixed git argv lists only, never a shell
import tarfile
import tomllib
from dataclasses import dataclass
from pathlib import Path

from .deploy_remote import KEPT, DeployError

GIT_SECONDS = 120
_PREFLIGHT = "alembic/preflight.py"
_TAG = re.compile(r"^v(\d+\.\d+\.\d+)$")
_ENTRY = re.compile(r"^(?!\.\.?$)[A-Za-z0-9._-]+$")  # a plain name, never "." or ".."


@dataclass(frozen=True)
class Release:
    tag: str
    version: str
    archive: Path
    entries: list[str]  # the archive's top-level names


def _git(repo: Path, *args: str) -> str:
    try:
        done = subprocess.run(  # nosec B603 B607  # argv list, no shell; the user's own git
            ["git", *args],
            cwd=repo,
            capture_output=True,
            text=True,
            encoding="utf-8",
            timeout=GIT_SECONDS,
            check=False,
        )
    except subprocess.TimeoutExpired:
        raise DeployError(f"git {' '.join(args)} gave no answer in {GIT_SECONDS} s") from None
    except OSError as exc:
        raise DeployError(f"git {' '.join(args)} couldn't start: {exc}") from None
    if done.returncode != 0:
        raise DeployError(f"git {' '.join(args)} failed: {done.stderr.strip()}")
    return done.stdout


def top_level_entries(archive: Path) -> list[str]:
    try:
        with tarfile.open(archive) as tar:
            names = {member.name.split("/", 1)[0] for member in tar.getmembers()}
    except (tarfile.TarError, OSError) as exc:
        raise DeployError(f"the release archive {archive.name} can't be read: {exc}") from None
    names.discard("")
    if bad := sorted(n for n in names if n in KEPT or not _ENTRY.match(n)):
        raise DeployError(f"the archive holds {bad}, which a deploy must never replace")
    return sorted(names)


def prepare(repo: Path, tag: str, work: Path) -> Release:
    """Check the tag and archive it into ``work``."""
    match = _TAG.match(tag)
    if not match:
        raise DeployError(f"{tag!r} isn't a release tag like v1.2.3")
    version = match.group(1)
    _git(repo, "rev-parse", "--verify", "--quiet", f"refs/tags/{tag}")
    try:
        declared = tomllib.loads(_git(repo, "show", f"{tag}:pyproject.toml"))["project"]["version"]
    except (tomllib.TOMLDecodeError, KeyError, TypeError) as exc:
        raise DeployError(f"{tag}'s pyproject.toml has no readable version: {exc}") from None
    if declared != version:
        raise DeployError(f"{tag}'s pyproject.toml says version {declared}")
    archive = work / f"renar-backend-{version}.tar"
    _git(repo, "archive", "--format=tar", "-o", str(archive), tag)
    return Release(tag, version, archive, top_level_entries(archive))


def ownership_sql(repo: Path, tag: str, work: Path) -> str:
    """The tag's own alembic/preflight.py query (the one its migration will
    run, whatever the checkout holds), asked as the app's role in prod."""
    path = work / "preflight.py"
    path.write_text(_git(repo, "show", f"{tag}:{_PREFLIGHT}"), encoding="utf-8")
    try:
        spec = importlib.util.spec_from_file_location("renar_alembic_preflight", path)
        module = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(module)
        return module.FOREIGN_OBJECTS_SQL.format(owner="current_user")
    except Exception as exc:  # the tag's own code: any failure is a clean stop, not a traceback
        raise DeployError(f"{tag}'s {_PREFLIGHT} can't give the ownership query: {exc!r}") from exc
