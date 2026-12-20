#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/25 10:06:10.172793
Revised: 2026/12/20 21:49:11.412701

How a personal-data export writes a date, an image and a title, the same in
every file of the archive.
"""

from datetime import UTC, datetime

from ..models import Image, MediaType, Title

# The neutral source names an export writes for each kind of title (format
# version 3, docs/design-decisions.md "Export format 3"). They name what a
# title is, never the supplier that answered for it.
SOURCES = {MediaType.film: "films", MediaType.tv_show: "series", MediaType.book: "books"}

# The archive's manifest: the importer refuses any archive without this one,
# or with another version (users/renar_import_refs.py).
MANIFEST = "manifest.json"
FORMAT = "renar-export"
FORMAT_VERSION = 3


def manifest() -> dict:
    return {"format": FORMAT, "version": FORMAT_VERSION, "exported_at": datetime.now(UTC).isoformat()}


def iso(dt: datetime | None) -> str | None:
    return dt.isoformat() if dt else None


def image_ref(image: Image | None) -> str | None:
    """Where the archive holds an uploaded image, or where one picked from
    TMDB came from."""
    if image is None:
        return None
    return image.source_url or f"images/{image.hash}.jpg"


def _supplier_ref(title: Title) -> str | None:
    """The title's id at the supplier it came from, as text; None for a title
    with no supplier id (a manual one), which the importer matches by name."""
    if title.media_type == MediaType.book:
        return title.openlibrary_work_id
    return str(title.tmdb_id) if title.tmdb_id is not None else None


def title_ref(title: Title | None) -> dict:
    """How every export file names a title: its neutral source, its supplier
    id as text, its name and year. The Renar title id is never written: it
    only means something on the server that issued it."""
    if title is None:
        return {"source": None, "ref": None, "title": None, "year": None}
    return {
        "source": SOURCES[title.media_type],
        "ref": _supplier_ref(title),
        "title": title.title,
        "year": title.year,
    }
