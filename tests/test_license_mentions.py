#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/30 21:33:35.478651
Revised: 2026/12/01 10:28:45.116836

Every mention of the licence in this repository's docs names the version
that the LICENSE file declares, so a public release never leaves open which
PayBack License terms apply, and a new LICENSE version can't go stale silently.
"""

import re
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
LICENSE_NAME = "PayBack License (PBL)"


def _license_version() -> str | None:
    match = re.search(r"^Version (\d+\.\d+)\s*$", (ROOT / "LICENSE").read_text(encoding="utf-8"), re.MULTILINE)
    return match.group(1) if match else None


def _documents() -> list[Path]:
    return [ROOT / "README.md", ROOT / "CONTRIBUTING.md", ROOT / "CONTRIBUTORS", *sorted((ROOT / "docs").glob("*.md"))]


def test_license_file_declares_a_version():
    assert _license_version() is not None


def test_every_license_mention_names_the_license_file_version():
    expected = f"{LICENSE_NAME} v{_license_version()}"
    unversioned = [
        f"{doc.name}:{text.count(chr(10), 0, hit.start()) + 1}"
        for doc in _documents()
        for text in [doc.read_text(encoding="utf-8")]
        for hit in re.finditer(re.escape(LICENSE_NAME), text)
        if not text.startswith(expected, hit.start())
    ]
    assert unversioned == [], f"licence mentioned without 'v{_license_version()}': {unversioned}"
