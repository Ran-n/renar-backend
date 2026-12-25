#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/25 18:48:25.675513
Revised: 2026/12/25 18:48:25.675513

The list of what the Rust server can't answer yet (tests/contract/unported.py) hides nothing else: a case that isn't
listed and differs is an error, and so is a listed one that answers as recorded again.
"""

import importlib.util
import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CONTRACT = ROOT / "tests" / "contract"


def _load(name: str):
    spec = importlib.util.spec_from_file_location(f"contract_{name}", CONTRACT / f"{name}.py")
    module = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = module  # a dataclass looks its own module up
    spec.loader.exec_module(module)
    return module


unported = _load("unported")
cases = _load("cases")
LISTED = CONTRACT / "unported.json"


def test_only_a_listed_case_may_differ():
    listed = unported.Unported(cases={"server/a/1": "waits"})
    ran = {"server/a/1", "server/a/2"}
    assert listed.left_after(ran, {"server/a/1": ["x"]}) == {}
    assert listed.left_after(ran, {"server/a/1": ["x"], "server/a/2": ["y"]}) == {"server/a/2": ["y"]}


def test_a_listed_case_that_is_right_must_leave_the_list():
    listed = unported.Unported(cases={"server/a/1": "waits"})
    assert list(listed.left_after({"server/a/1"}, {})) == ["server/a/1"]
    assert listed.left_after({"lists/a/1"}, {}) == {}  # another area ran


def test_without_a_file_nothing_is_listed():
    assert unported.read(None, "main") == unported.Unported()


def test_the_list_names_only_areas_and_cases_there_are():
    assert json.loads(LISTED.read_text(encoding="utf-8")).keys() == {"main", "guarded"}
    for profile in ("main", "guarded"):
        listed = unported.read(LISTED, profile)
        areas = {area["area"] for area in cases.areas(profile)}
        assert listed.areas.keys() <= areas
        assert listed.cases.keys() <= {name for name, _ in cases.every_case(profile)}
        assert all(listed.areas.values()) and all(listed.cases.values())  # each says why
