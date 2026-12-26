#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 06:17:33.279122
Revised: 2026/12/26 00:42:09.369375

A book's side of the Renar import (item 83): an export row's Open Library
work, authors and page count become the Title it names, its pages read and
own page count go on a new entry. An entry the account already has keeps the
larger pages read and fills an empty own page count and edition.

Everything comes from a file, so every value is checked as a request would
be: a work id that isn't one is ignored (the book falls back to its title
text, like a manual film), out-of-range pages are dropped and counted. A
work Open Library no longer knows falls back the same way. The shared Title
is filled from Open Library, never from the file, while Open Library
answers (catalog/book_titles.py). An edition is only restored through Open
Library, so a file can't plant facts on an edition row other readers share;
while Open Library is down, one already stored here is used, and any other the
reader chose waits on the entry for the daily ``book_edition_guess`` task.
"""

import logging
import re
from collections import Counter

from sqlalchemy.orm import Session

from ..catalog.authors import AuthorSpec
from ..catalog.book_titles import book_title_for
from ..catalog.editions import store_edition
from ..catalog.titles import TitleSpec
from ..models import Edition, EditionSource, LibraryEntry, MediaType, Title
from ..openlibrary import openlibrary_api
from ..openlibrary.openlibrary_http import OpenLibraryNotFound, OpenLibraryUnavailable
from ..schemas import MAX_PAGE_COUNT, MAX_PAGES_READ
from ..schemas.media import OPENLIBRARY_EDITION_ID
from . import renar_import_refs
from .import_limits import title_name, whole_between, year_value

_log = logging.getLogger(__name__)

_EDITION_ID = re.compile(OPENLIBRARY_EDITION_ID, re.ASCII)
# More authors than any book has; the rest of a longer list is ignored.
MAX_IMPORTED_AUTHORS = 50


def _matching(pattern: re.Pattern, value: object) -> str | None:
    return value if isinstance(value, str) and pattern.fullmatch(value) else None


def work_id(row: dict) -> str | None:
    """The book row's Open Library work id, None for anything that isn't one."""
    return renar_import_refs.title_ref(row).work_id


def _authors(value: object) -> tuple[AuthorSpec, ...]:
    """The row's authors by name alone, as an add by hand names them (routers/_book_entries.py):
    an author's row is shared and its name follows its id, so an id from a file would let the
    file rename that author for everybody."""
    authors = []
    for author in value[:MAX_IMPORTED_AUTHORS] if isinstance(value, list) else []:
        name = title_name(author.get("name")) if isinstance(author, dict) else ""
        if name:
            authors.append(AuthorSpec(name))
    return tuple(authors)


def _counted(row: dict, field: str, *, bounds: tuple[int, int], dropped: Counter[str]) -> int | None:
    """``row[field]`` within bounds; a value out of them is dropped and counted."""
    low, high = bounds
    value = whole_between(row.get(field), low, high)
    if value is None and row.get(field) is not None:
        dropped[f"{field} outside {low}-{high}"] += 1
    return value


def book_title(db: Session, row: dict, name: str, *, dropped: Counter[str]) -> Title | None:
    """The Title of an exported book: by its work, else by its title text. None when
    the work is gone and the row has no title text to match by (the caller skips it)."""
    spec = TitleSpec(
        MediaType.book,
        title=name,
        year=year_value(row.get("year")),
        openlibrary_work_id=work_id(row),
        page_count=_counted(row, "page_count", bounds=(1, MAX_PAGE_COUNT), dropped=dropped),
        authors=_authors(row.get("authors")),
    )
    if spec.openlibrary_work_id is None and row.get("ref") is not None:
        dropped["books with a malformed work id"] += 1
    try:
        return book_title_for(db, spec)
    except OpenLibraryNotFound:
        if not name:  # a blank title would be stored, and a second one would collide on its key
            return None
        _log.info("import: Open Library has no work %s; the book is matched by its title", spec.openlibrary_work_id)
        dropped["books whose work Open Library no longer has"] += 1
        return book_title_for(db, TitleSpec(MediaType.book, title=name, year=spec.year, authors=spec.authors))


def progress(row: dict, dropped: Counter[str]) -> dict:
    """A new book entry's pages read and own page count."""
    return {
        "pages_read": _counted(row, "pages_read", bounds=(0, MAX_PAGES_READ), dropped=dropped) or 0,
        "edition_pages": _counted(row, "edition_pages", bounds=(1, MAX_PAGE_COUNT), dropped=dropped),
    }


def reconcile_book(entry: LibraryEntry, row: dict, dropped: Counter[str]) -> bool:
    """An entry already in the library keeps the larger pages read, and an empty
    own page count is filled from the file. True when anything changed."""
    if entry.title_ref.media_type != MediaType.book:
        return False
    changed = False
    pages_read = _counted(row, "pages_read", bounds=(0, MAX_PAGES_READ), dropped=dropped)
    if pages_read is not None and pages_read > entry.pages_read:
        entry.pages_read = pages_read
        changed = True
    if entry.edition_pages is None:
        edition_pages = _counted(row, "edition_pages", bounds=(1, MAX_PAGE_COUNT), dropped=dropped)
        if edition_pages is not None:
            entry.edition_pages = edition_pages
            changed = True
    return changed


def _edition_of_work(edition_id: str, work: str) -> dict | None:
    """The edition as Open Library has it, None when it has none by that id or
    it is another work's. Raises OpenLibraryUnavailable."""
    try:
        found = openlibrary_api.edition(edition_id)
    except OpenLibraryNotFound:
        found = None
    if found is None or found["openlibrary_work_id"] != work:
        _log.info("import: edition %s isn't one of work %s; left for the daily guess", edition_id, work)
        return None
    return found


def give_wanted_edition(db: Session, entry: LibraryEntry) -> bool:
    """Give the entry the edition an import left waiting; False when Open Library
    has no such edition of its work (it is then guessed like any other).
    Raises OpenLibraryUnavailable. Doesn't commit."""
    found = _edition_of_work(entry.wanted_edition_id, entry.title_ref.openlibrary_work_id)
    if found is None:
        return False
    entry.edition_id = store_edition(db, entry.title_ref, found).id
    entry.edition_source = EditionSource.picked
    return True


class EditionRestorer:
    """Gives book entries without an edition their exported edition, from Open
    Library. Once Open Library fails, the rest of the run uses the editions
    already stored here, and leaves the others waiting (wanted_edition_id) for
    the daily ``book_edition_guess`` task."""

    def __init__(self, dropped: Counter[str]) -> None:
        self.open_library_down = False
        self.dropped = dropped

    def restore(self, db: Session, entry: LibraryEntry, row: dict) -> bool:
        """True when the entry got its edition now, or waits for it now."""
        edition = row.get("edition") if isinstance(row.get("edition"), dict) else {}
        edition_id = _matching(_EDITION_ID, edition.get("ref"))
        work = entry.title_ref.openlibrary_work_id
        if edition_id is None or work is None or entry.edition_id is not None:
            return False
        if not self.open_library_down:
            try:
                found = _edition_of_work(edition_id, work)
            except OpenLibraryUnavailable:
                _log.warning("import: Open Library unavailable; editions not stored here are left waiting")
                self.open_library_down = True
            else:
                return self._give(entry, store_edition(db, entry.title_ref, found) if found else None, row)
        stored = db.query(Edition).filter_by(openlibrary_edition_id=edition_id, title_id=entry.title_ref.id).first()
        return self._give(entry, stored, row) or self._leave_waiting(entry, edition_id, row)

    def _give(self, entry: LibraryEntry, stored: Edition | None, row: dict) -> bool:
        if stored is None:
            return False
        entry.edition_id = stored.id
        entry.edition_source = _source(row.get("edition_source"), self.dropped)
        return True

    def _leave_waiting(self, entry: LibraryEntry, edition_id: str, row: dict) -> bool:
        """Remember an edition the reader chose; a guess is simply guessed again."""
        if _source(row.get("edition_source"), self.dropped) == EditionSource.guess or entry.edition_source is not None:
            return False
        changed = entry.wanted_edition_id != edition_id
        entry.wanted_edition_id = edition_id
        return changed


def _source(value: object, dropped: Counter[str]) -> EditionSource:
    """How the reader chose the edition, as exported; a guess, when unknown,
    would be one the reader never made, so an unknown source is "picked" and
    counted in `dropped`."""
    try:
        return EditionSource(value)
    except ValueError:
        dropped["editions with an unknown source, kept as picked"] += 1
        return EditionSource.picked
