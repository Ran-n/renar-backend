#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 00:49:54.227369
Revised: 2026/12/15 15:36:47.769250

Before a git checkout moves to a release (update_check.prepare(), git mode): the tag must
hold what the signed release tarball holds. The tarball has already passed the same
checks a tarball install makes (its minisign signature by a built-in key states its
BLAKE3 sum, and the bytes match both). Then:

* every file of the tarball (but PKG-INFO, which the build writes) must be in
  `git archive <tag>` with the same bytes, and
* every file of the tag under one of the tarball's top-level paths (src/, alembic/,
  pyproject.toml, uv.lock, …: what the server runs) must be in the tarball.

So the code a checkout fast-forwards to is exactly code someone signed. Files of the tag
outside those paths (CI settings, BACKLOG.md) aren't in a release and aren't run by the
server; they move with the tag unsigned, and the check names how many there are in the
log. Any mismatch raises SourceMismatch naming the first files that differ.
"""

import io
import logging
import tarfile
from collections.abc import Callable
from pathlib import Path

_log = logging.getLogger(__name__)

STEP = "verify-source"
_BUILD_WRITTEN = frozenset({"PKG-INFO"})
_LISTED = 5  # how many differing files a refusal names


class SourceMismatch(Exception):
    pass


def members_of_tar(data: bytes, *, strip_top: bool) -> dict[str, bytes | None]:
    """Every non-directory member of a tar archive by path ('/'-separated), with the sdist's top folder
    stripped when asked: its bytes for a regular file, None for anything else (a symlink, a hard link),
    so a link a tag adds under a signed root is seen as a file the release lacks, not skipped."""
    members: dict[str, bytes | None] = {}
    with tarfile.open(fileobj=io.BytesIO(data)) as tar:
        for member in tar.getmembers():
            if member.isdir():
                continue
            name = member.name.split("/", 1)[1] if strip_top and "/" in member.name else member.name
            members[name] = tar.extractfile(member).read() if member.isfile() else None
    return members


def check(tarball: Path, tag: str, git_archive: Callable[[str], bytes]) -> None:
    """Raise SourceMismatch unless ``tag`` holds exactly the release tarball's files."""
    released = {
        name: data
        for name, data in members_of_tar(tarball.read_bytes(), strip_top=True).items()
        if name not in _BUILD_WRITTEN and data is not None
    }
    tagged = members_of_tar(git_archive(tag), strip_top=False)
    roots = {name.split("/", 1)[0] for name in released}
    differing = sorted(name for name, data in released.items() if tagged.get(name) != data)
    unsigned = sorted(name for name in tagged if name.split("/", 1)[0] in roots and name not in released)
    if differing or unsigned:
        named = ", ".join((differing + unsigned)[:_LISTED])
        raise SourceMismatch(
            f"{STEP}: the tag {tag} doesn't hold what the signed release holds "
            f"({len(differing)} file(s) differ, {len(unsigned)} not in the release: {named})"
        )
    outside = sum(1 for name in tagged if name.split("/", 1)[0] not in roots)
    _log.info("%s: %s matches the signed release (%d files; %d outside it)", STEP, tag, len(released), outside)
