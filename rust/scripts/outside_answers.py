#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/25 16:28:08.807371
Revised: 2026/12/25 16:38:51.206433

Writes what the catalogues answer while the contract is recorded, for the Rust contract server to answer too.

The recorder replaces TMDB, Open Library and Wikidata with today's test fakes over the made-up titles of
tests/contract/catalogue.py. This asks those fakes for everything they have and writes the answers down as
crates/tools/contract-server/answers.json, so both servers are told the same things.

    uv run python rust/scripts/outside_answers.py
"""

import base64
import json
import os
import sys
import tempfile
from pathlib import Path

import httpx
from throwaway import python_env

ROOT = Path(__file__).resolve().parents[2]
OUT = ROOT / "rust" / "crates" / "tools" / "contract-server" / "answers.json"
_KINDS = ("movie", "tv")
_LISTS = ("trending/{}/week", "{}/popular", "watch/providers/{}")
_PARTS = ("", "/external_ids", "/images", "/credits", "/watch/providers")


def _asked(handle, address: str) -> dict | None:
    """The fake's answer at an address, None for a refusal."""
    answer = handle(httpx.Request("GET", address))
    return answer.json() if answer.status_code == 200 else None


def _season_paths(kind: str, title: int, record: dict) -> list[str]:
    paths = []
    for season in record.get("details", {}).get("seasons", []) if kind == "tv" else []:
        path = f"{kind}/{title}/season/{season['season_number']}"
        paths.append(path)
        paths += [f"{path}/episode/{number}/images" for number in range(1, season["episode_count"] + 1)]
    return paths


def films() -> dict:
    """TMDB's answers by path, what a search looks through, and the names of the pictures."""
    from renar_backend import _test_tmdb as fake
    from renar_backend import _test_tmdb_series as series
    from renar_backend._test_images import png_bytes

    paths = [path.format(kind) for path in _LISTS for kind in _KINDS]
    for kind in _KINDS:
        for title, record in fake.MATCHING[kind].items():
            paths += [f"{kind}/{title}{part}" for part in _PARTS]
            paths += _season_paths(kind, title, record)
    told = {f"/{path}": _asked(fake.handle, f"https://api.themoviedb.org/3/{path}") for path in paths}
    records = [record for kind in _KINDS for record in fake.MATCHING[kind].values()]
    files = {record[side] for record in records for side in ("poster_path", "backdrop_path") if record[side]}
    files |= {one["file_path"] for record in records for group in record.get("images", {}).values() for one in group}
    files |= series.pictures()
    return {
        "paths": told,
        "search": {
            kind: [fake._listing(kind, record, title) for title, record in fake.MATCHING[kind].items()]
            for kind in _KINDS
        },
        "pictures": {file: _picture(png_bytes(sum(map(ord, file)))) for file in sorted(files)},
    }


def _picture(content: bytes) -> str:
    return base64.b64encode(content).decode()


def books() -> dict:
    """Open Library's answers by path, what a search looks through, and the covers by number."""
    from renar_backend import _test_upstreams as fake
    from renar_backend._test_images import png_bytes

    works, editions = fake.WORKS, fake.EDITIONS
    paths = ["/trending/daily.json", "/trending/yearly.json"]
    paths += [f"/works/{work['id']}{tail}" for work in works for tail in (".json", "/editions.json")]
    paths += [f"/books/{edition['id']}.json" for edition in editions]
    paths += [f"/isbn/{edition['isbn13']}.json" for edition in editions]
    covers = {one["cover"] for one in (*works, *editions) if one["cover"] is not None}
    return {
        "paths": {path: _asked(fake.handle, f"https://openlibrary.org{path}") for path in paths},
        "search": [fake._search_doc(work) for work in works],
        "covers": {str(cover): _picture(png_bytes(cover)) for cover in sorted(covers)},
    }


def links() -> dict:
    """Wikidata's rows, by the work or the item that a query names."""
    from renar_backend import _test_wikidata as fake

    rows = {work: fake._screen_rows(work) for work in fake.SCREEN_LINKS}
    return rows | {item: fake._book_rows(item) for item in fake.BOOK_OF_ITEM}


def main() -> None:
    """Asks and writes."""
    sys.path[:0] = [str(ROOT / "src"), str(ROOT / "tests" / "contract")]
    with tempfile.TemporaryDirectory() as folder:
        # The modules read their settings when they are imported; no database is reached.
        os.environ.update(python_env("postgresql+psycopg://nobody@127.0.0.1:1/none", Path(folder)))
        import catalogue

        catalogue.install()
        answers = {"films": films(), "books": books(), "links": links()}
    OUT.write_text(json.dumps(answers, ensure_ascii=False, indent=1) + "\n", encoding="utf-8", newline="\n")
    print(f"{OUT.relative_to(ROOT)}: {len(answers['films']['paths'])} answers about films and series")


if __name__ == "__main__":
    main()
