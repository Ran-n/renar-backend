#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/25 13:56:21.241881
Revised: 2026/12/25 13:56:21.241881

Reads the case files (`cases/*.json`, `cases/guarded/*.json`) and refuses a misspelt one before anything runs.

A file is one area: `{"area", "about", "scenarios": [...]}`. A scenario starts from an empty server, makes its
`users`, applies its `settings`, then runs its `steps` in order; every step that is not `setup` is one case with
one recorded file. README.md, "Adding a case", describes each key for whoever writes one.

Not here: sending the steps (runner.py), nor which route a case covers (routes.py).
"""

import json
import re
from collections.abc import Iterator
from pathlib import Path

HERE = Path(__file__).resolve().parent
CASES = HERE / "cases"
_FILE_KEYS = {"area", "about", "scenarios"}
_SCENARIO_KEYS = {"name", "about", "users", "settings", "steps"}
_STEP_KEYS = {
    "id",
    "note",
    "call",
    "as",
    "via",
    "bearer",
    "query",
    "json",
    "form",
    "files",
    "content",
    "headers",
    "expect",
    "save",
    "volatile",
    "repeat",
    "until",
    "setup",
}
_USER_KEYS = {"name", "premium", "reviewer", "confirm", "sign_in"}
_METHODS = {"GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS"}
_NAME = re.compile(r"[a-z0-9][a-z0-9-]*")
# Steps to these prefixes prepare a state and are never cases of their own.
TEST_ONLY_PREFIXES = ("/_itest/", "/_contract/")


class BadCase(Exception):
    """A case file that can't be run as written; the message names the file and the place."""


def _require_keys(found: dict, allowed: set[str], where: str) -> None:
    unknown = sorted(found.keys() - allowed)
    if unknown:
        raise BadCase(f"{where}: unknown keys {unknown} (known: {sorted(allowed)})")


def _check_step(step: dict, where: str) -> None:
    _require_keys(step, _STEP_KEYS, where)
    method, _, path = str(step.get("call", "")).partition(" ")
    if method not in _METHODS or not path.startswith(("/", "{{")):
        raise BadCase(f'{where}: "call" must be "METHOD /path", not {step.get("call")!r}')
    if not isinstance(step.get("expect"), int):
        raise BadCase(f'{where}: "expect" must be the status the step is written to get')
    if not is_setup(step) and not _NAME.fullmatch(str(step.get("id", ""))):
        raise BadCase(f'{where}: a case needs an "id" of lower-case letters, digits and hyphens')
    if sum(key in step for key in ("json", "form", "content")) > 1:
        raise BadCase(f"{where}: give one body: json, form or content")


def _check_scenario(scenario: dict, where: str) -> None:
    _require_keys(scenario, _SCENARIO_KEYS, where)
    if not _NAME.fullmatch(str(scenario.get("name", ""))):
        raise BadCase(f'{where}: a scenario needs a "name" of lower-case letters, digits and hyphens')
    for user in scenario.get("users", []):
        if isinstance(user, dict):
            _require_keys(user, _USER_KEYS, f"{where}, user {user.get('name')}")
    seen: set[str] = set()
    for position, step in enumerate(scenario.get("steps", []), 1):
        _check_step(step, f"{where}, step {position}")
        if step.get("id") in seen:
            raise BadCase(f"{where}: two cases are called {step['id']!r}")
        seen.add(step.get("id", f"setup-{position}"))


def is_setup(step: dict) -> bool:
    """Whether a step only prepares a state: marked so, or a call to a test-only route."""
    path = step["call"].partition(" ")[2] if "call" in step else ""
    return bool(step.get("setup")) or path.startswith(TEST_ONLY_PREFIXES)


def load_file(path: Path) -> dict:
    """One area file, checked."""
    try:
        area = json.loads(path.read_text(encoding="utf-8"))
    except ValueError as exc:
        raise BadCase(f"{path.name}: not valid JSON ({exc})") from exc
    _require_keys(area, _FILE_KEYS, path.name)
    if area.get("area") != path.stem:
        raise BadCase(f'{path.name}: "area" must be the file\'s name, {path.stem!r}')
    names: set[str] = set()
    for scenario in area.get("scenarios", []):
        _check_scenario(scenario, f"{path.name}, scenario {scenario.get('name')!r}")
        if scenario["name"] in names:
            raise BadCase(f"{path.name}: two scenarios are called {scenario['name']!r}")
        names.add(scenario["name"])
    return area


def folder_of(profile: str) -> Path:
    """Where a profile's case files are: the guarded ones (the abuse guard on) have their own folder."""
    return CASES if profile == "main" else CASES / profile


def areas(profile: str, only: str | None = None) -> list[dict]:
    """Every area of a profile in name order, or the one asked for."""
    files = sorted(folder_of(profile).glob("*.json"))
    if only is not None:
        files = [path for path in files if path.stem == only]
        if not files:
            raise BadCase(f"no area {only!r} in {folder_of(profile)}")
    return [load_file(path) for path in files]


def _cases_of(area: dict) -> Iterator[tuple[str, dict]]:
    for scenario in area["scenarios"]:
        for step in scenario["steps"]:
            if not is_setup(step):
                yield f"{area['area']}/{scenario['name']}/{step['id']}", step


def every_case(profile: str) -> Iterator[tuple[str, dict]]:
    """Each case of a profile as (its name `area/scenario/id`, its step)."""
    for area in areas(profile):
        yield from _cases_of(area)
