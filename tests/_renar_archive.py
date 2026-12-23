#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/23 13:25:42.620641
Revised: 2026/12/23 13:25:42.620641

Renar export archives made by hand for the import tests: the JSON files given,
the pictures given, and the import run on them in this thread.
"""

import io
import json

import py7zr
from PIL import Image as PILImage

from renar_backend.users import export_format, renar_import

FILM = {"source": "films", "ref": "603", "title": "The Matrix", "year": 1999}
SHOW = {"source": "series", "ref": "1399", "title": "Game of Thrones", "year": 2011}


def film(name: str, **fields) -> dict:
    """A film named by its title alone, as an export names a manual one."""
    return {"source": "films", "ref": None, "title": name, "year": None, **fields}


def jpeg(color: tuple[int, int, int] = (200, 30, 30), size: tuple[int, int] = (20, 30)) -> bytes:
    out = io.BytesIO()
    PILImage.new("RGB", size, color).save(out, format="JPEG")
    return out.getvalue()


def archive(pictures: dict[str, bytes] | None = None, **files) -> bytes:
    buf = io.BytesIO()
    with py7zr.SevenZipFile(buf, "w") as members:
        members.writestr(json.dumps(export_format.manifest()), export_format.MANIFEST)
        for name, content in {"profile": {}, **files}.items():
            members.writestr(json.dumps(content), f"{name}.json")
        for name, content in (pictures or {}).items():
            members.writestr(content, name)
    return buf.getvalue()


def run_import(user_id: int, data: bytes) -> dict:
    """The run's summary; it must have ended well."""
    renar_import.run(user_id, data)
    result = renar_import.progress(user_id)
    assert (result["finished"], result["error"]) == (True, None)
    return result["summary"]
