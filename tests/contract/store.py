#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/25 13:56:21.922112
Revised: 2026/12/25 13:56:21.922112

Where the recorded answers live and how they are written: one file a case, under
`recorded/<profile>/<area>/<scenario>/<position>-<id>.json`, as JSON with sorted keys so two recordings diff line
by line.

Shared by the recorder, which writes them, and the checker, which reads them back.
"""

import json
import shutil
from pathlib import Path

import runner

HERE = Path(__file__).resolve().parent
RECORDED = HERE / "recorded"


def path_of(folder: Path, result: runner.Result, position: int) -> Path:
    """The file of a case in its profile's folder; `position` is its place in its scenario, so files list in order."""
    area, scenario, name = result.case.split("/")
    return folder / area / scenario / f"{position:02d}-{name}.json"


def clear_area(folder: Path, area: str) -> None:
    """Remove an area's recorded files before it is recorded again, so a deleted case leaves no file behind."""
    if (folder / area).is_dir():
        shutil.rmtree(folder / area)


def write(path: Path, result: runner.Result) -> None:
    """Write one case: its name, the request as the case file has it, and the answer."""
    path.parent.mkdir(parents=True, exist_ok=True)
    record = {"case": result.case, "request": result.request, "response": result.answer}
    text = json.dumps(record, indent=2, sort_keys=True, ensure_ascii=False)
    path.write_text(text + "\n", encoding="utf-8", newline="\n")


def read(path: Path) -> dict | None:
    """A recorded case, or None when it was never recorded."""
    if not path.is_file():
        return None
    return json.loads(path.read_text(encoding="utf-8"))
