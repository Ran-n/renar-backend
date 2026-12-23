#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 06:05:47.346813
Revised: 2026/12/23 12:42:47.944846

The reader's edition of a book in the library (item 76): guessed when a
book is added, picked by its Open Library id, or named by an ISBN, on
POST /media and PATCH /media/{id}. Changing the edition keeps pages_read.

An edition of another work is a 422; an ISBN no edition has is a 404. While
Open Library is down a guess is skipped (logged at WARNING) and the daily
``book_edition_guess`` task makes it later; a picked edition or an ISBN
needs Open Library, so it answers 502 then.
"""

import logging

from fastapi import HTTPException, status
from sqlalchemy.orm import Session

from ..catalog.editions import guess_edition, store_edition
from ..models import Edition, EditionSource, LibraryEntry, MediaType, Title
from ..openlibrary import openlibrary_api
from ..openlibrary.openlibrary_http import OpenLibraryNotFound, OpenLibraryUnavailable
from ._media_fields import fill_finished_pages

_log = logging.getLogger(__name__)

NO_BOOK_WITH_ISBN = "No book with that ISBN"
EDITION_OF_ANOTHER_BOOK = "That edition belongs to another book"

# An edition as openlibrary_api maps it, and how the reader named it.
type NamedEdition = tuple[dict, EditionSource]
# The edition an entry gets and where it came from; no edition when a guess found none.
type ChosenEdition = tuple[dict | None, EditionSource]


def _ol_edition_of(db: Session, edition_id: int) -> str:
    """The catalog's id of the edition a Renar ``edition_id`` names; 404 when there is none."""
    row = db.get(Edition, edition_id)
    if row is None:
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Not found")
    return row.openlibrary_edition_id


def _named_edition(ol_edition_id: str | None, isbn: str | None) -> dict:
    """The edition ``ol_edition_id`` or ``isbn`` names (exactly one is given)."""
    try:
        if isbn is not None:
            return openlibrary_api.edition_by_isbn(isbn)
        return openlibrary_api.edition(ol_edition_id)
    except OpenLibraryNotFound:
        detail = NO_BOOK_WITH_ISBN if isbn is not None else "Not found"
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail=detail) from None


def _set(db: Session, item: LibraryEntry, edition: dict | None, *, source: EditionSource) -> None:
    item.edition_id = store_edition(db, item.title_ref, edition).id if edition else None
    item.edition_source = source


def _of_work(edition: dict, work_id: str | None) -> dict:
    """``edition`` when it is one of ``work_id``'s, else the 422."""
    if work_id is None or edition["openlibrary_work_id"] != work_id:
        _log.info(
            "edition %s is of work %s, not %s",
            edition["openlibrary_edition_id"],
            edition["openlibrary_work_id"],
            work_id,
        )
        raise HTTPException(status_code=status.HTTP_422_UNPROCESSABLE_CONTENT, detail=EDITION_OF_ANOTHER_BOOK)
    return edition


def _source(isbn: str | None) -> EditionSource:
    return EditionSource.isbn if isbn is not None else EditionSource.picked


def set_named_edition(db: Session, item: LibraryEntry, *, edition_id: int | None, isbn: str | None) -> None:
    """Give ``item`` the edition the reader picked or the ISBN names."""
    ol_id = _ol_edition_of(db, edition_id) if edition_id is not None else None
    edition = _of_work(_named_edition(ol_id, isbn), item.title_ref.openlibrary_work_id)
    _set(db, item, edition, source=_source(isbn))


def clear_edition(item: LibraryEntry) -> None:
    """The reader chose no edition: kept as ``picked`` with none, so the daily
    guess (which fills entries with no source) leaves it alone. The API shows
    no source without an edition."""
    item.edition_id = None
    item.edition_source = EditionSource.picked


def _guess(work_id: str, language: str | None) -> ChosenEdition | None:
    """The edition of the work to guess for a reader of ``language``; None
    while Open Library is down, so a later run can try again."""
    try:
        editions = openlibrary_api.editions(work_id)
    except OpenLibraryUnavailable:
        _log.warning("Open Library unavailable: no edition guessed yet for a book of work %s", work_id)
        return None
    except OpenLibraryNotFound:
        _log.info("Open Library has no editions of work %s; a book of it has no guessed edition", work_id)
        editions = []
    return guess_edition(editions, language), EditionSource.guess


def guess_for(db: Session, item: LibraryEntry, language: str | None) -> bool:
    """Guess ``item``'s edition by ``language``. False (nothing set) while
    Open Library is down; a guess that finds no edition is stored as one, so
    it isn't tried again."""
    guessed = _guess(item.title_ref.openlibrary_work_id, language)
    if guessed is None:
        return False
    edition, source = guessed
    _set(db, item, edition, source=source)
    return True


def named_edition_for_create(db: Session, data, work_id: str | None) -> NamedEdition | None:
    """The edition a POST /media body names, checked against its work before
    anything is stored, so a wrong edition adds nothing; None when it names none."""
    if data.edition_id is None and data.isbn is None:
        return None
    ol_id = _ol_edition_of(db, data.edition_id) if data.edition_id is not None else None
    edition = _named_edition(ol_id, data.isbn)
    return _of_work(edition, work_id), _source(data.isbn)


def edition_for_title(title: Title, named: NamedEdition | None, language: str | None) -> ChosenEdition | None:
    """The edition a new entry of ``title`` gets: the one the body named, else
    a guess in ``language``. Asks Open Library and writes nothing; None for
    anything that isn't a book with a work, and while Open Library is down."""
    if title.media_type != MediaType.book or title.openlibrary_work_id is None:
        return None
    return named if named is not None else _guess(title.openlibrary_work_id, language)


def give_edition(db: Session, item: LibraryEntry, chosen: ChosenEdition | None) -> None:
    """Write what edition_for_title chose on the entry. Doesn't commit."""
    title: Title = item.title_ref
    if title.media_type != MediaType.book or title.openlibrary_work_id is None:
        return
    if chosen is not None:
        edition, source = chosen
        _set(db, item, edition, source=source)
    db.flush()
    db.refresh(item, ["edition"])
    fill_finished_pages(item)  # the edition's pages may be the total now
    # a title made by this request holds its genres in Open Library's order:
    # read them back in the database's (by name), as every later GET does
    db.expire(title, ["genre_rows"])


def edition_on_update(db: Session, item: LibraryEntry, changed: dict) -> None:
    """Apply a PATCH's ``edition_id`` or ``isbn`` (popped from ``changed``)."""
    if "edition_id" not in changed and "isbn" not in changed:
        return
    edition_id, isbn = changed.pop("edition_id", None), changed.pop("isbn", None)
    if edition_id is None and isbn is None:
        clear_edition(item)  # any book may drop its edition, one with no Open Library work too
        return
    if item.title_ref.openlibrary_work_id is None:
        raise HTTPException(status_code=status.HTTP_422_UNPROCESSABLE_CONTENT, detail=EDITION_OF_ANOTHER_BOOK)
    set_named_edition(db, item, edition_id=edition_id, isbn=isbn)
