#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/25 18:44:14.198012
Revised: 2026/12/25 18:48:25.715051

Checks the Rust server against the whole recorded contract (`tests/contract`), quickly: a contract server of its own
for every area, several at once. `scripts/ci.sh` runs it.

    uv run python rust/scripts/contract_check.py rust/target/debug/renar-contract-server
    uv run python rust/scripts/contract_check.py rust/target/debug/renar-contract-server --at-once 2

Each server chooses its own free port and works on a schema and a folder of its own, which it takes away when it is
told to stop. Every one is stopped, also when a check fails or this script is interrupted. What isn't ported yet is
listed in `tests/contract/unported.json`, and nowhere else.

Exits 0 when nothing differs but what is listed there, else 1.
"""

import argparse
import logging
import re
import subprocess
import sys
import tempfile
import time
from collections.abc import Iterator
from concurrent.futures import ThreadPoolExecutor
from contextlib import contextmanager
from pathlib import Path
from typing import NamedTuple

import httpx

_log = logging.getLogger("contract_check")
CONTRACT = Path(__file__).resolve().parents[2] / "tests" / "contract"
sys.path.insert(0, str(CONTRACT))
import cases  # noqa: E402  # the checker's own reader, beside the cases
import unported  # noqa: E402

_LISTED = CONTRACT / "unported.json"
_READY = re.compile(r"answering on (http://\S+)")
_START_S = 60
_STOP_S = 30


class Job(NamedTuple):
    """An area of the contract, recorded in a profile."""

    profile: str
    area: str


def _jobs() -> list[Job]:
    """Every area that is ported, those with the most cases first: the last one to start should be a short one."""
    found = []
    for profile in ("main", "guarded"):
        left_out = unported.read(_LISTED, profile).areas
        for area in cases.areas(profile, None):
            if area["area"] in left_out:
                _log.info("%s left out: %s", area["area"], left_out[area["area"]])
                continue
            steps = sum(len(scenario["steps"]) for scenario in area["scenarios"])
            found.append((steps, Job(profile, area["area"])))
    return [job for _, job in sorted(found, reverse=True)]


def _address(server: subprocess.Popen, output: Path) -> str:
    """Where a server that was just started answers, once it says so."""
    end = time.monotonic() + _START_S
    while time.monotonic() < end:
        written = output.read_text(encoding="utf-8", errors="replace")
        if ready := _READY.search(written):
            return ready[1]
        if server.poll() is not None:
            break
        time.sleep(0.05)
    raise RuntimeError(f"the server didn't start: {output.read_text(encoding='utf-8', errors='replace')[-2000:]}")


def _stop(server: subprocess.Popen, address: str | None) -> None:
    """Has a server take its schema away and end. One that doesn't is killed, and its schema stays for the sweep
    of the next test run."""
    if address is not None and server.poll() is None:
        try:
            httpx.post(f"{address}/_contract/stop", timeout=_STOP_S)
            server.wait(_STOP_S)
        except (httpx.HTTPError, subprocess.TimeoutExpired) as exc:
            _log.warning("a server had to be killed: %s", exc)
    if server.poll() is None:
        server.kill()
        server.wait()


@contextmanager
def _serving(program: Path, profile: str) -> Iterator[str]:
    """A contract server for as long as this lasts; gives its address."""
    with tempfile.TemporaryDirectory(prefix="renar-contract-") as folder:
        output = Path(folder) / "output.txt"
        command = [str(program), "--port", "0", "--profile", profile]
        address = None
        with output.open("wb") as written:
            server = subprocess.Popen(command, stdin=subprocess.DEVNULL, stdout=written, stderr=written)
            try:
                address = _address(server, output)
                yield address
            finally:
                _stop(server, address)


def _check(program: Path, job: Job) -> bool:
    """Check one area; whether all is well. Its report is shown whole, so those of others don't mix with it."""
    started = time.monotonic()
    options = ["--profile", job.profile, "--area", job.area, "--unported", str(_LISTED)]
    try:
        with _serving(program, job.profile) as address:
            command = [sys.executable, str(CONTRACT / "check.py"), address, *options]
            done = subprocess.run(command, capture_output=True, encoding="utf-8", errors="replace", check=False)
    except (OSError, RuntimeError) as exc:
        _log.error("%s, %s: not checked: %s", job.area, job.profile, exc)
        return False
    seconds = time.monotonic() - started
    _log.info("%s, %s (%.0f s)\n%s", job.area, job.profile, seconds, (done.stdout + done.stderr).strip())
    return done.returncode == 0


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("program", type=Path, help="the built renar-contract-server")
    parser.add_argument("--at-once", type=int, default=4, help="how many areas are checked side by side (4)")
    args = parser.parse_args()
    logging.basicConfig(level=logging.INFO, format="%(message)s")
    logging.getLogger("httpx").setLevel(logging.WARNING)  # it logs every request
    program = args.program.resolve()
    if not program.exists():
        program = program.with_suffix(".exe")  # Windows doesn't look for it when a folder is named
    jobs = _jobs()
    with ThreadPoolExecutor(args.at_once) as pool:
        well = list(pool.map(lambda job: _check(program, job), jobs))
    wrong = [f"{job.area} ({job.profile})" for job, is_well in zip(jobs, well, strict=True) if not is_well]
    if wrong:
        _log.error("the contract isn't kept in: %s", ", ".join(wrong))
        sys.exit(1)


if __name__ == "__main__":
    main()
