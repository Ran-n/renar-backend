#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/25 13:56:21.327589
Revised: 2026/12/25 18:44:14.252827

Checks a running server against the recorded contract: sends the same cases to its address and reports every
difference from the recorded files. Only the placeholders of rules.py are let through.

    uv run python tests/contract/check.py http://127.0.0.1:8000
    uv run python tests/contract/check.py http://127.0.0.1:8000 --area lists
    uv run python tests/contract/check.py http://127.0.0.1:8000 --profile guarded

The server must be a throwaway one started in its test mode: every scenario begins by emptying it through
`POST /_contract/reset` (README.md, "What the other server needs"). The address must be on this PC unless
`--not-local` says the server elsewhere is a throwaway too.

Exits 0 when every case matches, 1 when any differs or could not run, 2 when the check could not start.
"""

import argparse
import logging
import sys
from pathlib import Path
from urllib.parse import urlsplit

import answers
import cases
import httpx
import runner
import store
import unported

_log = logging.getLogger("contract.check")
_LOOPBACK = frozenset({"127.0.0.1", "localhost", "::1"})
_TIMEOUT_S = 120


def _differences(recorded: dict | None, result: runner.Result) -> list[str]:
    """What is wrong with one case, one line each; empty when it matches its recorded file."""
    if result.answer is None:
        return [result.problem or "not run"]
    if recorded is None:
        return ["no recorded file: record this case first"]
    return answers.differences(recorded["response"], result.answer, "response")


def _check_area(client: httpx.Client, area: dict, folder: Path) -> tuple[set[str], dict[str, list[str]]]:
    """Run an area; (the cases that ran, the differing ones with their lines)."""
    ran, differing = set(), {}
    for scenario in area["scenarios"]:
        found = runner.run_scenario(client, area["area"], scenario)
        for position, result in enumerate(found, 1):
            ran.add(result.case)
            lines = _differences(store.read(store.path_of(folder, result, position)), result)
            if lines:
                differing[result.case] = lines
    return ran, differing


def _report(count: int, differing: dict[str, list[str]], waiting: int) -> None:
    for case, lines in differing.items():
        _log.warning("%s", case)
        for line in lines:
            _log.warning("    %s", line)
    _log.info("%d cases checked, %d differ", count, len(differing))
    if waiting:
        _log.info("%d more differ and are listed as not ported yet", waiting)


def _require_reachable(client: httpx.Client) -> None:
    """Fail early, with one clear line, when the address answers nothing or is not in its test mode."""
    try:
        health = client.get("/health")
        reset = client.post("/_contract/reset")
    except httpx.HTTPError as exc:
        raise SystemExit(f"the server at {client.base_url} does not answer: {exc}") from exc
    if health.status_code != 200 or reset.status_code != 200:
        raise SystemExit(
            f"{client.base_url}: /health answered {health.status_code} and /_contract/reset {reset.status_code}; "
            "start the server in its test mode"
        )


def _arguments() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("address", help="where the server under check answers, e.g. http://127.0.0.1:8000")
    parser.add_argument("--profile", choices=("main", "guarded"), default="main")
    parser.add_argument("--area", help="check only this area (a case file's name)")
    parser.add_argument("--recorded", type=Path, default=store.RECORDED, help="where the recorded files are")
    parser.add_argument("--unported", type=Path, help="a list of what the server can't answer yet (unported.py)")
    parser.add_argument("--not-local", action="store_true", help="the address is elsewhere and is a throwaway server")
    return parser.parse_args()


def main() -> None:
    args = _arguments()
    logging.basicConfig(level=logging.INFO, format="%(message)s")
    logging.getLogger("httpx").setLevel(logging.WARNING)  # it logs every request
    if urlsplit(args.address).hostname not in _LOOPBACK and not args.not_local:
        _log.error(
            "not started: every scenario empties the server, and %s is not on this PC",
            args.address,
        )
        sys.exit(2)
    try:
        areas = cases.areas(args.profile, args.area)
    except cases.BadCase as exc:
        _log.error("not started: %s", exc)
        sys.exit(2)
    listed = unported.read(args.unported, args.profile)
    ran, differing = set(), {}
    with httpx.Client(base_url=args.address.rstrip("/"), timeout=_TIMEOUT_S, follow_redirects=False) as client:
        _require_reachable(client)
        for area in areas:
            if area["area"] in listed.areas:
                _log.info("%s left out: %s", area["area"], listed.areas[area["area"]])
                continue
            cases_run, found = _check_area(client, area, args.recorded / args.profile)
            ran |= cases_run
            differing |= found
    wrong = listed.left_after(ran, differing)
    _report(len(ran), wrong, waiting=len(differing.keys() & listed.cases.keys()))
    sys.exit(1 if wrong else 0)


if __name__ == "__main__":
    main()
