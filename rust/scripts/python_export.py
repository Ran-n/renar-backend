#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/25 19:34:02.029192
Revised: 2026/12/25 19:34:02.029192

Writes the export that the Rust server's tests import (`python_export.7z`), packed as the Python
server packs one: py7zr's own filters, BCJ and LZMA2, in one block. Everything in it is made up.

    uv run python rust/scripts/python_export.py
"""

import io
import json
from pathlib import Path

import py7zr
from PIL import Image

TARGET = Path(__file__).parents[1] / "crates/app/server/tests/it/transfers/python_export.7z"
PICTURE = f"images/{'a' * 64}.jpg"
FILM = {"source": "films", "ref": "949", "title": "Heat", "year": 1995}
PARTS = {
    "profile": {"username": "someone", "show_original_titles": True},
    "library": [{**FILM, "status": "completed", "rating": 91, "notes": "Paseniño, 静か", "poster": PICTURE}],
    "lists": [{"name": "Best", "items": [FILM]}],
    "comments": [{"id": 1, **FILM, "text": "a start"}, {"id": 2, "parent_id": 1, "text": "an answer"}],
}


def _picture() -> bytes:
    out = io.BytesIO()
    Image.new("RGB", (20, 30), (200, 30, 30)).save(out, format="JPEG")
    return out.getvalue()


def main() -> None:
    with py7zr.SevenZipFile(TARGET, "w") as archive:
        archive.writestr(json.dumps({"format": "renar-export", "version": 3}), "manifest.json")
        for name, content in PARTS.items():
            archive.writestr(json.dumps(content), f"{name}.json")
        archive.writestr(_picture(), PICTURE)


if __name__ == "__main__":
    main()
