#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/25 13:56:21.509034
Revised: 2026/12/25 13:56:21.509034

Records the contract: runs every case against today's server and writes each request with its whole answer.

The server runs in this process (env.py), answers on a free port of 127.0.0.1 (serve.py) and keeps its data in a
schema made for the run and dropped at its end, with made-up data and fake outside services. Nothing real is touched,
and the run refuses to start unless the database address is a local scratch one.

    uv run python tests/contract/record.py                      every area of the main profile
    uv run python tests/contract/record.py --area lists         one area
    uv run python tests/contract/record.py --profile guarded    the cases that need the abuse guard on

A case that does not get the status it was written for is still written, and listed at the end: the run then
exits 1, because either the case or the server is not what the other expects.
"""

import argparse
import logging
import sys
from pathlib import Path

import cases
import env
import httpx
import runner
import serve
import store

_log = logging.getLogger("contract.record")
_TIMEOUT_S = 120


def _record_area(client: httpx.Client, area: dict, folder: Path) -> list[runner.Result]:
    """Record an area into a profile's folder, replacing what it held."""
    store.clear_area(folder, area["area"])
    results: list[runner.Result] = []
    for scenario in area["scenarios"]:
        found = runner.run_scenario(client, area["area"], scenario)
        for position, result in enumerate(found, 1):
            if result.answer is not None:
                store.write(store.path_of(folder, result, position), result)
        results += found
    return results


def _report(results: list[runner.Result]) -> int:
    """Say what was written and what went another way than its case expected; the number of those."""
    unexpected = [result for result in results if not result.as_expected]
    _log.info(
        "%d cases recorded, %d not as their case expects",
        len(results) - len(unexpected),
        len(unexpected),
    )
    for result in unexpected:
        got = result.problem or f"answered {result.answer['status']}"
        _log.warning("%s: expected %d, %s", result.case, result.expected, got)
    return len(unexpected)


def _write_coverage(app) -> None:
    import routes

    routes.write(app.openapi())


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--profile", choices=env.PROFILES, default="main")
    parser.add_argument("--area", help="record only this area (a case file's name)")
    parser.add_argument("--out", type=Path, default=store.RECORDED, help="where the recorded files go")
    args = parser.parse_args()
    logging.basicConfig(level=logging.INFO, format="%(levelname)s %(name)s: %(message)s")
    try:
        areas = cases.areas(args.profile, args.area)
        app = env.boot(args.profile)
    except (cases.BadCase, env.NotThrowaway) as exc:
        _log.error("not started: %s", exc)
        sys.exit(2)
    results: list[runner.Result] = []
    # A redirect is recorded, not followed: the 303 and its cookie are the answer, and check.py does the same.
    with (
        serve.running(app) as address,
        httpx.Client(base_url=address, timeout=_TIMEOUT_S, follow_redirects=False) as client,
    ):
        for area in areas:
            _log.info("recording %s", area["area"])
            results += _record_area(client, area, args.out / args.profile)
    _write_coverage(app)
    sys.exit(1 if _report(results) else 0)


if __name__ == "__main__":
    main()
