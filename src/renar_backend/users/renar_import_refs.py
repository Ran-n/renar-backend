#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 20:38:09.158326
Revised: 2026/12/14 17:45:19.680969

The import side of the neutral title reference (users/export_format.py's
title_ref): a row's `{"source", "ref", "title", "year"}` read back into a
media type and a supplier id, checked as a request would be. Also the
archive's manifest check: an export without this format's manifest, or with
another version, is refused before any of it is read.

A reference whose source is unknown reads as no title at all (its row is
dropped and counted by the importer); one whose ref isn't an id of its kind
reads as a title by name alone, like a manual one.
"""

import json
import logging
import re
from dataclasses import dataclass

from ..models import MediaType
from ..schemas.media import OPENLIBRARY_WORK_ID
from .export_format import FORMAT, FORMAT_VERSION, MANIFEST, SOURCES
from .import_limits import ImportRefusedError, tmdb_id_value

_log = logging.getLogger(__name__)

REFUSAL = "This export is from an older version of Renar and can't be imported"

_MEDIA_TYPES = {neutral: kind for kind, neutral in SOURCES.items()}
_TMDB_REF = re.compile(r"[1-9]\d{0,9}", re.ASCII)
_WORK_REF = re.compile(OPENLIBRARY_WORK_ID, re.ASCII)


@dataclass(frozen=True)
class TitleRef:
    """What an export row names: its media type (None for an unknown
    source), and its supplier id, a film's or show's TMDB id or a book's
    Open Library work id, None when the ref isn't one."""

    media_type: MediaType | None
    tmdb_id: int | None
    work_id: str | None


_NO_TITLE = TitleRef(None, None, None)


def _tmdb_id(ref: object) -> int | None:
    """A TMDB id as the export writes it (text), within the bounds a row may hold."""
    if isinstance(ref, str) and _TMDB_REF.fullmatch(ref):
        return tmdb_id_value(int(ref))
    return None


def _work_id(ref: object) -> str | None:
    return ref if isinstance(ref, str) and _WORK_REF.fullmatch(ref) else None


def title_ref(row: object) -> TitleRef:
    """The title a row names. Reads only the neutral fields; nothing else in the row is looked at."""
    source = row.get("source") if isinstance(row, dict) else None
    media_type = _MEDIA_TYPES.get(source) if isinstance(source, str) else None
    if media_type is None:
        return _NO_TITLE
    if media_type == MediaType.book:
        return TitleRef(media_type, None, _work_id(row.get("ref")))
    return TitleRef(media_type, _tmdb_id(row.get("ref")), None)


def _current(manifest: object) -> bool:
    return (
        isinstance(manifest, dict)
        and manifest.get("format") == FORMAT
        and type(manifest.get("version")) is int
        and manifest["version"] == FORMAT_VERSION
    )


def check_manifest(members: dict[str, bytes]) -> None:
    """Refuses, with REFUSAL, an archive whose manifest is missing, unreadable or of another version."""
    raw = members.get(MANIFEST)
    try:
        manifest = json.loads(raw) if raw is not None else None
    except (ValueError, RecursionError) as exc:  # not JSON, or nested too deep to parse: no manifest
        _log.info("the export's manifest isn't readable JSON: %s", type(exc).__name__)
        manifest = None
    if not _current(manifest):
        raise ImportRefusedError(REFUSAL)
