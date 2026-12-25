#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/25 18:43:50.960579
Revised: 2026/12/25 18:43:50.960579

Reads `unported.json`: the cases a server that is still being written can't answer yet, and why.

It has the areas left out whole, which are not run, and single cases, which are run and may differ. One of those
that answers as recorded is an error too: it must leave the list, or nobody would notice when it breaks again.
When the list is empty, delete the file and the option that names it.

Not here: running the cases (check.py).
"""

import json
from dataclasses import dataclass, field
from pathlib import Path


@dataclass(frozen=True)
class Unported:
    """What may be missing: areas by name, cases as `area/scenario/step`; each with its reason."""

    areas: dict[str, str] = field(default_factory=dict)
    cases: dict[str, str] = field(default_factory=dict)

    def left_after(self, ran: set[str], differing: dict[str, list[str]]) -> dict[str, list[str]]:
        """The cases that are wrong all the same: those that differ and aren't listed, and those that are listed
        and don't differ any more."""
        wrong = {case: lines for case, lines in differing.items() if case not in self.cases}
        ported = sorted(ran & self.cases.keys() - differing.keys())
        return wrong | {case: ["answers as recorded now: take it out of the list"] for case in ported}


def read(path: Path | None, profile: str) -> Unported:
    """The list for a profile; an empty one without a file."""
    if path is None:
        return Unported()
    listed = json.loads(path.read_text(encoding="utf-8"))[profile]
    return Unported(listed["areas"], listed["cases"])
