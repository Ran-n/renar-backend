#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 05:41:49.144561
Revised: 2026/12/15 10:23:47.049156

The Open Library calls Renar makes (item 73). Each answers in Renar's own
shapes (mapping.py) and raises ``OpenLibraryUnavailable`` when Open Library
fails, never an empty answer that would look like "nothing found".

Open Library has no "popular" list; a year of trending is the nearest
steady one, so ``trending("yearly")`` stands in for it.
"""

import logging

from ..catalog.isbn import clean_isbn10, normalize_isbn
from ..media.http_cache import TTLCache
from . import mapping
from .openlibrary_http import (
    CACHE_TTL_SECONDS,
    OpenLibraryNotFound,
    OpenLibraryUnavailable,
    cover_bytes,
    openlibrary_get,
)

_log = logging.getLogger(__name__)

LIST_LIMIT = 20
TRENDING_PERIODS = ("daily", "yearly")


def _listed(data: dict, key: str, path: str) -> list:
    """The list an answer holds under ``key``. An answer without it is broken,
    not empty: OpenLibraryUnavailable, so it never reads as "nothing found"."""
    found = data.get(key)
    if not isinstance(found, list):
        _log.warning("Open Library's %s answered without a %r list", path, key)
        raise OpenLibraryUnavailable(path)
    return found


def search(q: str, lang: str) -> list[dict]:
    """Book candidates matching ``q``, favouring editions in ``lang``."""
    data = openlibrary_get("/search.json", {"q": q, "fields": mapping.SEARCH_FIELDS, "limit": LIST_LIMIT, "lang": lang})
    return mapping.candidates(_listed(data, "docs", "/search.json"), LIST_LIMIT)


def trending(period: str) -> list[dict]:
    """Open Library's trending works for ``period`` (one of TRENDING_PERIODS)."""
    if period not in TRENDING_PERIODS:
        raise ValueError(f"unknown trending period {period!r}")
    path = f"/trending/{period}.json"
    data = openlibrary_get(path, {"limit": LIST_LIMIT})
    return mapping.candidates(_listed(data, "works", path), LIST_LIMIT)


def _work_json(work_id: str) -> tuple[str, dict]:
    """The work's own record and its id, following one merge redirect."""
    work = openlibrary_get(f"/works/{work_id}.json")
    kind = work.get("type")
    if isinstance(kind, dict) and kind.get("key") == "/type/redirect":
        target = mapping.work_id_of(work.get("location"))
        if target is None or target == work_id:
            raise OpenLibraryNotFound(work_id)
        _log.info("Open Library work %s is merged into %s", work_id, target)
        work_id, work = target, openlibrary_get(f"/works/{target}.json")
    return work_id, work


def work(work_id: str, lang: str = "en") -> dict:
    """A book's details (mapping.details); OpenLibraryNotFound for an unknown work."""
    work_id, record = _work_json(work_id)
    data = openlibrary_get(
        "/search.json",
        {"q": f"key:/works/{work_id}", "fields": mapping.SEARCH_FIELDS, "limit": 1, "lang": lang},
    )
    docs = data.get("docs")
    doc = docs[0] if isinstance(docs, list) and docs and isinstance(docs[0], dict) else None
    if doc is not None and mapping.work_id_of(doc.get("key")) != work_id:
        _log.warning(
            "Open Library's search for work %s answered work %r; its fields are ignored", work_id, doc.get("key")
        )
        doc = None
    return mapping.details(work_id, record, doc)


def cover(cover_id: int, size: str) -> bytes:
    """One cover's bytes; OpenLibraryNotFound when Open Library has no image for it."""
    if size not in mapping.COVER_SIZES:
        raise ValueError(f"unknown cover size {size!r}")
    return cover_bytes(cover_id, size)


# ---------- editions (item 76) ----------

# The most editions read for one work: one request. A few works have
# thousands (Pride and Prejudice: about 4,000); the first thousand Open
# Library lists stand for them.
EDITIONS_CAP = 1000
# Mapped edition lists are kept apart from the JSON cache: a work's raw list
# can be megabytes, its mapped one a fraction of that, and only a few works
# are looked at in any 6 hours.
_editions_cache = TTLCache(ttl_seconds=CACHE_TTL_SECONDS, max_entries=64)


def _strings(record: dict, key: str) -> list[str]:
    """The text entries of the list ``key`` of an edition record; anything else is left out."""
    values = record.get(key)
    return [v for v in values if isinstance(v, str)] if isinstance(values, list) else []


def _isbns(record: dict) -> tuple[str | None, str | None]:
    """The edition's first valid ISBN-13 (an ISBN-10 converted when it has
    none) and first valid ISBN-10."""
    tens = [clean_isbn10(v) for v in _strings(record, "isbn_10")]
    thirteens = [normalize_isbn(v) for v in _strings(record, "isbn_13")]
    isbn_10 = next((v for v in tens if v), None)
    isbn_13 = next((v for v in thirteens if v and len(v) == 13), None) or (normalize_isbn(isbn_10) if isbn_10 else None)
    return isbn_13, isbn_10


def edition_of(record: dict) -> dict | None:
    """An edition record in Renar's shape (mapping.edition), with its work id."""
    out = mapping.edition(record, *_isbns(record))
    return out | {"openlibrary_work_id": mapping.edition_work_id(record)} if out else None


def editions(work_id: str) -> list[dict]:
    """The work's editions (at most EDITIONS_CAP), in Open Library's order."""
    hit = _editions_cache.get((work_id,))
    if hit is not None:
        return hit
    path = f"/works/{work_id}/editions.json"
    entries = _listed(openlibrary_get(path, {"limit": EDITIONS_CAP}, cache=False), "entries", path)
    found = [edition_of(e) for e in entries if isinstance(e, dict)]
    result = [e for e in found if e is not None]
    _editions_cache.put((work_id,), result)
    return result


def edition(edition_id: str) -> dict:
    """One edition by its Open Library id; OpenLibraryNotFound when there is none."""
    found = edition_of(openlibrary_get(f"/books/{edition_id}.json"))
    if found is None:
        raise OpenLibraryNotFound(edition_id)
    return found


def edition_by_isbn(isbn_13: str) -> dict:
    """The edition an ISBN-13 names (Open Library redirects /isbn/ to it);
    OpenLibraryNotFound when no edition has it."""
    found = edition_of(openlibrary_get(f"/isbn/{isbn_13}.json"))
    if found is None:
        raise OpenLibraryNotFound(isbn_13)
    return found
