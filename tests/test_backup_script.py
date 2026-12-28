#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/28 05:59:05.816518
Revised: 2026/12/28 06:04:29.690650

The nightly dump, ``scripts/backup/renar-backup``, run with stand-ins for the
server's programs: a dump gets its name only when it is whole and has its
checksum, and old ones go however the night ends, but never the newest.
"""

import os
import re
import shutil
import subprocess
import time
from pathlib import Path

import pytest

SCRIPT = Path(__file__).resolve().parents[1] / "scripts" / "backup" / "renar-backup"
TODAY = "renar-2027-01-31.dump"
FAKES = f"""
date() {{ echo {TODAY[6:16]}; }}
install() {{ :; }}
chown() {{ :; }}
runuser() {{ shift 3; "$@"; }}
pg_dump() {{ printf whole >"$4"; }}
b3sum() {{ echo abc; }}
"""
WITHOUT_B3SUM = 'command() { [ "$2" != b3sum ]; }\n'

pytestmark = pytest.mark.skipif(shutil.which("bash") is None, reason="needs bash")


def _keep(folder: Path, name: str, days: int) -> None:
    for path in (folder / name, folder / f"{name}.b3"):
        path.write_text("old", encoding="utf-8")
        then = time.time() - days * 86400 - 60
        os.utime(path, (then, then))


def _night(folder: Path, broken: str = "") -> tuple[int, str, list[str]]:
    """Runs it, and gives its exit code, what it complained of and the dumps there are."""
    script = SCRIPT.read_text(encoding="utf-8")
    script, found = re.subn(r"^DIR=.*$", f"DIR='{folder.as_posix()}'", script, flags=re.MULTILINE)
    assert found == 1
    argv = [shutil.which("bash"), "-c", FAKES + broken + script]
    ended = subprocess.run(argv, capture_output=True, text=True, check=False)
    return ended.returncode, ended.stderr, sorted(path.name for path in folder.iterdir())


def test_a_good_night_leaves_a_dump_with_its_checksum_and_drops_the_old(tmp_path):
    _keep(tmp_path, "renar-2027-01-17.dump", 14)
    _keep(tmp_path, "renar-2027-01-18.dump", 13)
    code, _, names = _night(tmp_path)
    assert code == 0
    assert names == ["renar-2027-01-18.dump", "renar-2027-01-18.dump.b3", TODAY, f"{TODAY}.b3"]
    assert (tmp_path / TODAY).read_text(encoding="utf-8") == "whole"
    assert (tmp_path / f"{TODAY}.b3").read_text(encoding="utf-8") == f"abc  {TODAY}\n"


@pytest.mark.parametrize(
    "broken",
    [WITHOUT_B3SUM, 'pg_dump() { printf half >"$4"; return 1; }\n', "b3sum() { return 1; }\n"],
    ids=["no b3sum", "the dump fails", "the checksum fails"],
)
def test_a_failed_night_still_drops_the_old_but_never_the_newest(tmp_path, broken):
    _keep(tmp_path, "renar-2027-01-01.dump", 30)
    _keep(tmp_path, "renar-2027-01-02.dump", 29)
    code, said, names = _night(tmp_path, broken)
    assert code == 1
    assert names == ["renar-2027-01-02.dump", "renar-2027-01-02.dump.b3"]
    assert ("b3sum isn't installed" in said) == (broken == WITHOUT_B3SUM)


def test_a_first_night_that_fails_leaves_nothing(tmp_path):
    assert _night(tmp_path, "pg_dump() { return 1; }\n")[::2] == (1, [])
