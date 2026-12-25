#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/25 13:56:21.605602
Revised: 2026/12/25 13:56:21.605602

Writes coverage.md: every route of the server's OpenAPI description with the cases that call it, the routes no
case calls (with the reason noted in uncovered.json), and the calls to routes the description leaves out (the
admin panel, the pages).

The recorder runs this with the live description. Without a server:

    python tests/contract/routes.py --openapi <openapi.json>
"""

import argparse
import json
import logging
import re
from pathlib import Path

import cases

_log = logging.getLogger(__name__)

HERE = Path(__file__).resolve().parent
COVERAGE = HERE / "coverage.md"
UNCOVERED = HERE / "uncovered.json"
_PROFILES = ("main", "guarded")
_PARAMETER = re.compile(r"\{[^{}/]+\}")
_FILE_HEADER = re.compile(r"<!--.*?-->\s*", re.DOTALL)
_SAVED = re.compile(r"\{\{\w+\}\}")


def described_routes(spec: dict) -> list[str]:
    """`METHOD /path/{param}` for every operation, in the description's order (the order routes are tried)."""
    return [f"{method.upper()} {path}" for path, operations in spec["paths"].items() for method in operations]


def _pattern(route: str) -> re.Pattern[str]:
    method, _, path = route.partition(" ")
    parts = [re.escape(part) for part in _PARAMETER.split(path)]
    return re.compile(re.escape(method) + " " + "[^/]+".join(parts))


def route_called(call: str, routes: list[str]) -> str | None:
    """The described route a case's call lands on: the first that matches, as the server picks it."""
    concrete = _SAVED.sub("1", call)
    return next((route for route in routes if _pattern(route).fullmatch(concrete)), None)


def _calls_by_route(
    routes: list[str],
) -> tuple[dict[str, list[str]], dict[str, list[str]]]:
    """(cases by described route, cases by call for the calls no described route answers)."""
    described: dict[str, list[str]] = {route: [] for route in routes}
    outside: dict[str, list[str]] = {}
    for profile in _PROFILES:
        for name, step in cases.every_case(profile):
            label = name if profile == "main" else f"{profile}:{name}"
            route = route_called(step["call"], routes)
            if route is None:
                outside.setdefault(_SAVED.sub("{id}", step["call"]), []).append(label)
            else:
                described[route].append(label)
    return described, outside


def _table(rows: dict[str, list[str]]) -> list[str]:
    lines = ["| Route | Cases |", "|---|---|"]
    lines += [f"| `{route}` | {len(names)}: {', '.join(names)} |" for route, names in rows.items()]
    return lines


def _notes(title: str, intro: str, notes: dict[str, str]) -> list[str]:
    lines = [f"## {title}", "", intro, "", "| Where | What is left out, and why |", "|---|---|"]
    return [*lines, *[f"| `{where}` | {why} |" for where, why in notes.items()], ""]


def _missing_rows(missing: list[str], reasons: dict[str, str]) -> list[str]:
    unexplained = "no reason noted: add a case, or a line under without_case in uncovered.json"
    return [f"| `{route}` | {reasons.get(route, unexplained)} |" for route in missing]


def markdown(spec: dict) -> str:
    """The whole of coverage.md for this description and the case files as they are now."""
    routes = described_routes(spec)
    described, outside = _calls_by_route(routes)
    noted = json.loads(UNCOVERED.read_text(encoding="utf-8"))
    covered = {route: names for route, names in described.items() if names}
    missing = [route for route, names in described.items() if not names]
    cases_count = sum(len(names) for names in described.values()) + sum(len(names) for names in outside.values())
    lines = [
        "# Coverage of the contract",
        "",
        "Written by `routes.py` from the server's OpenAPI description and the case files. Do not edit by hand;",
        "the reasons come from `uncovered.json`.",
        "",
        f"**{len(covered)} of {len(routes)} described routes have at least one case** ({cases_count} cases in all). "
        f"{len(missing)} have none; {len(outside)} more calls go to routes the description leaves out.",
        "",
        "## Routes with cases",
        "",
        *_table(covered),
        "",
        "## Routes without a case",
        "",
        "| Route | Why |",
        "|---|---|",
        *_missing_rows(missing, noted["without_case"]),
        "",
        *_notes("Covered in part", "Routes with cases that still leave an answer out.", noted["in_part"]),
        "## Calls outside the description",
        "",
        "The admin panel, the pages and the bait paths are not in the OpenAPI description.",
        "",
        *_table(dict(sorted(outside.items()))),
        "",
        *_notes("Outside the description and not called", "Hidden routes no case calls.", noted["outside"]),
    ]
    return "\n".join(lines)


def write(spec: dict) -> Path:
    """Write coverage.md, keeping the file header it has; returns its path."""
    old = COVERAGE.read_text(encoding="utf-8") if COVERAGE.is_file() else ""
    header = _FILE_HEADER.match(old)
    COVERAGE.write_text((header[0] if header else "") + markdown(spec), encoding="utf-8", newline="\n")
    _log.info("coverage written to %s", COVERAGE)
    return COVERAGE


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--openapi",
        type=Path,
        required=True,
        help="a saved OpenAPI description of the server",
    )
    args = parser.parse_args()
    logging.basicConfig(level=logging.INFO, format="%(message)s")
    write(json.loads(args.openapi.read_text(encoding="utf-8")))


if __name__ == "__main__":
    main()
