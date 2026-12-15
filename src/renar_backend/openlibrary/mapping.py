#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 05:41:49.170805
Revised: 2026/12/15 10:23:37.584793

Open Library JSON to Renar's shapes (item 73): pure functions, no I/O.

A list item is shaped like a library candidate, ready for POST /media:
``media_type``, ``openlibrary_work_id``, ``title``, ``year``, ``authors``,
``page_count`` and ``poster_url`` (this backend's own cover URL, never
Open Library's, so covers load from one host and are cached once).
"""

import re

from ..image_urls import cover_image_url
from ..schemas.common import MAX_PAGE_COUNT, stored_cover_url
from .ids import AUTHOR_ID, EDITION_ID, WORK_ID

COVER_SIZES = ("S", "M", "L")
MAX_GENRES = 20
_MAX_DESCRIPTION = 5000
# The search fields every list and the details ask for.
SEARCH_FIELDS = "key,title,author_name,author_key,first_publish_year,cover_i,number_of_pages_median,language"


def work_id_of(key: object) -> str | None:
    """``OL45883W`` from ``/works/OL45883W`` (or the bare id); None when it isn't one."""
    if not isinstance(key, str):
        return None
    bare = key.removeprefix("/works/")
    return bare if WORK_ID.fullmatch(bare) else None


def cover_url(cover_id: object) -> str | None:
    """The public URL of an Open Library cover (None for no cover). The stored form (stored_cover_url) is for
    a title's own poster column only; an answer never carries it (item 85)."""
    return None if stored_cover_url(cover_id) is None else cover_image_url(cover_id)


def _year(value: object) -> int | None:
    return value if isinstance(value, int) and not isinstance(value, bool) and -3000 <= value <= 2100 else None


def _list_of(value: object) -> list:
    """``value`` when it is a list, else an empty one: a field of another type is no list of anything."""
    return value if isinstance(value, list) else []


def _page_count(value: object) -> int | None:
    if isinstance(value, int) and not isinstance(value, bool) and 0 < value <= MAX_PAGE_COUNT:
        return value
    return None


def _authors(doc: dict) -> list[dict]:
    """The doc's authors in order, each with its Open Library id when it has a valid one."""
    names = _list_of(doc.get("author_name"))
    keys = _list_of(doc.get("author_key"))
    authors = []
    for i, name in enumerate(names):
        if not isinstance(name, str) or not name.strip():
            continue
        key = keys[i] if i < len(keys) else None
        author_id = key if isinstance(key, str) and AUTHOR_ID.fullmatch(key) else None
        authors.append({"openlibrary_author_id": author_id, "name": name.strip()[:300]})
    return authors[:20]


def candidate(doc: dict) -> dict | None:
    """One search or trending doc as a book candidate; None without a work id or a title."""
    work_id = work_id_of(doc.get("key"))
    title = doc.get("title")
    if work_id is None or not isinstance(title, str) or not title.strip():
        return None
    return {
        "media_type": "book",
        "openlibrary_work_id": work_id,
        "title": title.strip()[:300],
        "year": _year(doc.get("first_publish_year")),
        "authors": _authors(doc),
        "page_count": _page_count(doc.get("number_of_pages_median")),
        "poster_url": cover_url(doc.get("cover_i")),
    }


def candidates(docs: list, limit: int = 20) -> list[dict]:
    """Every usable doc of a list, at most ``limit``."""
    found = [candidate(d) for d in docs if isinstance(d, dict)]
    return [c for c in found if c is not None][:limit]


def description(work: dict) -> str | None:
    """A work's description, given as a string or as ``{"value": ...}``."""
    raw = work.get("description")
    if isinstance(raw, dict):
        raw = raw.get("value")
    if not isinstance(raw, str) or not raw.strip():
        return None
    return raw.strip()[:_MAX_DESCRIPTION]


def genres(work: dict) -> list[str]:
    """The first subjects of a work, as genres."""
    subjects = work.get("subjects")
    if not isinstance(subjects, list):
        return []
    return [s.strip()[:100] for s in subjects if isinstance(s, str) and s.strip()][:MAX_GENRES]


def _first_cover(work: dict) -> object:
    covers = work.get("covers")
    return next((c for c in covers if isinstance(c, int) and c > 0), None) if isinstance(covers, list) else None


def details(work_id: str, work: dict, doc: dict | None) -> dict:
    """A book's details: the work's own description and subjects, plus the
    search fields of the same work (authors, year, pages, cover). Without a
    search doc, the work's own title and first cover stand in."""
    base = candidate(doc) if doc else None
    if base is None:
        title = work.get("title") if isinstance(work.get("title"), str) else work_id
        base = {
            "media_type": "book",
            "openlibrary_work_id": work_id,
            "title": title.strip()[:300] or work_id,
            "year": None,
            "authors": [],
            "page_count": None,
            "poster_url": cover_url(_first_cover(work)),
        }
    return base | {"overview": description(work), "genres": genres(work)}


# ---------- editions (item 76) ----------

_LANGUAGE = re.compile(r"/languages/([a-z]{3})", re.ASCII)
_YEAR_IN_DATE = re.compile(r"(?<!\d)(\d{4})(?!\d)")


def _edition_year(date: object) -> int | None:
    """The last four-digit year in an edition's free-text publish_date ("March 2003", "2021-01-03")."""
    years = _YEAR_IN_DATE.findall(date) if isinstance(date, str) else []
    return _year(int(years[-1])) if years else None


def _first_text(values: object, limit: int) -> str | None:
    if isinstance(values, list):
        return next((v.strip()[:limit] for v in values if isinstance(v, str) and v.strip()), None)
    return None


def _language(record: dict) -> str | None:
    for item in _list_of(record.get("languages")):
        key = item.get("key") if isinstance(item, dict) else None
        found = _LANGUAGE.fullmatch(key) if isinstance(key, str) else None
        if found:
            return found.group(1)
    return None


def edition_work_id(record: dict) -> str | None:
    """The work an edition record belongs to (its first ``works`` key)."""
    works = record.get("works")
    first = works[0] if isinstance(works, list) and works and isinstance(works[0], dict) else {}
    return work_id_of(first.get("key"))


def edition(record: dict, isbn_13: str | None, isbn_10: str | None) -> dict | None:
    """An Open Library edition record in Renar's shape; None without a valid
    edition key. The ISBNs come already checked (catalog/isbn.py)."""
    key = record.get("key")
    edition_id = key.removeprefix("/books/") if isinstance(key, str) else None
    if edition_id is None or not EDITION_ID.fullmatch(edition_id):
        return None
    cover_id = _first_cover(record)
    return {
        "openlibrary_edition_id": edition_id,
        "isbn_13": isbn_13,
        "isbn_10": isbn_10,
        "page_count": _page_count(record.get("number_of_pages")),
        "publisher": _first_text(record.get("publishers"), 300),
        "publish_year": _edition_year(record.get("publish_date")),
        "language": _language(record),
        "cover_id": cover_id if isinstance(cover_id, int) else None,
        "poster_url": cover_url(cover_id),
    }
