#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/15 15:40:00.000000
Revised: 2026/12/15 18:25:12.146562

git_release_check.check: a tag may move a checkout only to the files of the
signed release. Pure archives built in memory, no git: a link (symlink) a tag
adds under a signed root is a file the release lacks, and is refused rather
than skipped; a matching tag, and an extra file outside the release's roots,
pass.
"""

import io
import tarfile
from pathlib import Path

import pytest

from renar_backend import git_release_check


def _archive(members: list[tuple[str, str, object]]) -> bytes:
    """A tar archive of (name, kind, payload): kind "file" (bytes) or "link" (target)."""
    buf = io.BytesIO()
    with tarfile.open(fileobj=buf, mode="w") as tar:
        for name, kind, payload in members:
            info = tarfile.TarInfo(name)
            if kind == "link":
                info.type = tarfile.SYMTYPE
                info.linkname = str(payload)
                tar.addfile(info)
            else:
                info.size = len(payload)
                tar.addfile(info, io.BytesIO(payload))
    return buf.getvalue()


_RELEASED = _archive([
    ("renar_backend-0.2.0/pyproject.toml", "file", b"[project]\n"),
    ("renar_backend-0.2.0/src/renar_backend/__init__.py", "file", b"x = 1\n"),
])


@pytest.fixture
def tarball(tmp_path: Path) -> Path:
    path = tmp_path / "renar_backend-0.2.0.tar.gz"
    path.write_bytes(_RELEASED)
    return path


def _tag(*members: tuple[str, str, object]) -> bytes:
    """A git archive of a tag: the release's files, plus ``members``."""
    base = [
        ("pyproject.toml", "file", b"[project]\n"),
        ("src/renar_backend/__init__.py", "file", b"x = 1\n"),
    ]
    return _archive(base + list(members))


def test_a_tag_holding_exactly_the_release_passes(tarball):
    git_release_check.check(tarball, "v0.2.0", lambda _name: _tag())


def test_a_symlink_a_tag_adds_under_a_signed_root_is_refused(tarball):
    tagged = _tag(("src/renar_backend/evil.py", "link", "/tmp/evil.py"))
    with pytest.raises(git_release_check.SourceMismatch, match=r"evil\.py"):
        git_release_check.check(tarball, "v0.2.0", lambda _tag: tagged)


def test_a_symlink_replacing_a_released_file_is_refused(tarball):
    tagged = _archive([
        ("pyproject.toml", "file", b"[project]\n"),
        ("src/renar_backend/__init__.py", "link", "../elsewhere.py"),
    ])
    with pytest.raises(git_release_check.SourceMismatch, match=r"__init__\.py"):
        git_release_check.check(tarball, "v0.2.0", lambda _tag: tagged)


def test_a_regular_file_a_tag_adds_under_a_signed_root_is_refused(tarball):
    tagged = _tag(("src/renar_backend/sneaky.py", "file", b"y = 2\n"))
    with pytest.raises(git_release_check.SourceMismatch, match=r"sneaky\.py"):
        git_release_check.check(tarball, "v0.2.0", lambda _tag: tagged)


def test_a_link_outside_the_release_roots_is_not_a_release_file(tarball):
    tagged = _tag(("docs/notes.md", "link", "../README.md"))
    git_release_check.check(tarball, "v0.2.0", lambda _tag: tagged)
