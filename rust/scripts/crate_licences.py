#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/25 18:34:48.721801
Revised: 2026/12/25 18:34:48.721801

Writes the crates the Rust server is made of, with their versions and licences, for the About card
of the admin panel (crates/api/panel/data/crates.json).

Only what ends up in the program is listed: no build tools and nothing that only tests use. A test
of the panel fails when a recorded version is no longer the one in Cargo.lock.

    uv run python rust/scripts/crate_licences.py
"""

import json
import subprocess
from pathlib import Path

RUST = Path(__file__).resolve().parents[1]
OUT = RUST / "crates" / "api" / "panel" / "data" / "crates.json"
SERVER = "renar-server"


def _is_built_in(dependency: dict) -> bool:
    return any(kind["kind"] is None for kind in dependency["dep_kinds"])


def _used(metadata: dict) -> set[str]:
    """The ids of every package the server is built from, its own included."""
    needs = {
        node["id"]: [dep["pkg"] for dep in node["deps"] if _is_built_in(dep)] for node in metadata["resolve"]["nodes"]
    }
    pending = [package["id"] for package in metadata["packages"] if package["name"] == SERVER]
    seen: set[str] = set()
    while pending:
        package = pending.pop()
        if package not in seen:
            seen.add(package)
            pending += needs[package]
    return seen


def main() -> None:
    asked = ["cargo", "metadata", "--format-version", "1", "--locked"]
    answer = subprocess.run(asked, cwd=RUST, check=True, capture_output=True, encoding="utf-8")
    metadata = json.loads(answer.stdout)
    used = _used(metadata)
    rows = sorted(
        [package["name"], package["version"], package["license"] or "see its LICENSE file"]
        for package in metadata["packages"]
        if package["id"] in used and package["source"] is not None
    )
    lines = ",\n".join(f"  {json.dumps(row, ensure_ascii=False)}" for row in rows)
    OUT.write_text(f"[\n{lines}\n]\n", encoding="utf-8", newline="\n")
    print(f"{len(rows)} crates")


if __name__ == "__main__":
    main()
