#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 06:08:15.726845
Revised: 2026/12/10 19:58:43.870210

Open Library editions for the edition tests (items 76, 85): recorded edition
records of one work, served by ``open_library_editions``, and the editions
the editions list stores, returned as Renar ids by ``store_editions``. Each
test module wraps them in its own ``library`` and ``editions`` fixtures.
"""

from _book_helpers import book_title_id
from _openlibrary_helpers import WORK

from renar_backend.database import SessionLocal
from renar_backend.models import Edition
from renar_backend.openlibrary import openlibrary_api

EDITIONS_PATH = f"/works/{WORK}/editions.json"


def record(edition_id: str, *, work: str = WORK, **fields) -> dict:
    """An Open Library edition record as /works/{id}/editions.json lists it."""
    rec = {"key": f"/books/{edition_id}", "works": [{"key": f"/works/{work}"}]}
    if "pages" in fields:
        rec["number_of_pages"] = fields["pages"]
    if "year" in fields:
        rec["publish_date"] = f"March {fields['year']}"
    if "lang" in fields:
        rec["languages"] = [{"key": f"/languages/{fields['lang']}"}]
    if "isbn" in fields:
        rec["isbn_13"] = [fields["isbn"]]
    if "cover" in fields:
        rec["covers"] = [fields["cover"]]
    if "publisher" in fields:
        rec["publishers"] = [fields["publisher"]]
    return rec


ENGLISH = record("OL1M", pages=432, year=2003, lang="eng", isbn="9780141439518", cover=8091016, publisher="Penguin")
SPANISH_OLD = record("OL2M", pages=400, year=1990, lang="spa")
SPANISH_NEW = record("OL3M", pages=512, year=2015, lang="spa", cover=1234)
SPANISH_NO_PAGES = record("OL4M", year=2020, lang="spa")
ALL = [ENGLISH, SPANISH_OLD, SPANISH_NEW, SPANISH_NO_PAGES]


def open_library_editions(fake):
    """Open Library with the work, its four editions and the English one by id and ISBN."""
    fake.record_work()
    fake.json[EDITIONS_PATH] = {"entries": ALL}
    fake.json["/books/OL1M.json"] = ENGLISH
    fake.json["/isbn/9780141439518.json"] = ENGLISH
    fake.json["/books/OL9M.json"] = record("OL9M", work="OL1W", pages=10)
    return fake


def store_editions(client, headers) -> dict[str, int]:
    """The Renar ids of the work's four editions, stored the way the editions
    list stores them (a listed edition has one), keyed by Open Library's id."""
    client.get(f"/catalog/{book_title_id()}/editions", headers=headers)
    with SessionLocal() as db:
        return {row.openlibrary_edition_id: row.id for row in db.query(Edition)}


def mapped(*records: dict) -> list[dict]:
    return [openlibrary_api.edition_of(r) for r in records]
