#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 20:38:09.091064
Revised: 2026/12/14 18:48:50.221771

The book side of the catalog (items 76, 85): a book's editions and the
lookup by ISBN. The book <-> screen links are in routers/catalog_adaptations.py.

Open Library failing is the usual 502 "The book catalog is unavailable"
(main.py's handler).
"""

import logging

from fastapi import APIRouter, Depends, HTTPException, Path, Query, status
from sqlalchemy.orm import Session

from ..catalog.editions import ordered_editions, store_edition, store_editions
from ..catalog.isbn import normalize_isbn
from ..catalog.title_ids import catalog_key, resolve_title
from ..catalog.title_seen import upsert_seen_titles
from ..database import get_db
from ..models import Edition, MediaType, Title, User
from ..openlibrary import openlibrary_api
from ..openlibrary.openlibrary_http import OpenLibraryNotFound
from ..schemas.catalog import IsbnLookupOut
from ..schemas.media import EditionOut
from ..users.auth import get_current_user
from ._book_editions import NO_BOOK_WITH_ISBN
from ._catalog_answers import details_answer
from .catalog import LANGUAGE, TITLE_ID

router = APIRouter(prefix="/catalog", tags=["catalog"])
_log = logging.getLogger(__name__)

EDITIONS_PAGE = 50
NOT_AN_ISBN = "Not a valid ISBN"
_NOT_FOUND = "Not found"


def edition_out(row: Edition) -> dict:
    """An edition as the API names it: Renar's ``edition_id`` and its cover."""
    return {
        "edition_id": row.id,
        "isbn_13": row.isbn_13,
        "isbn_10": row.isbn_10,
        "page_count": row.page_count,
        "publisher": row.publisher,
        "publish_year": row.publish_year,
        "language": row.language,
        "cover_id": row.cover_id,
    }


@router.get("/{title_id}/editions", response_model=list[EditionOut])
def catalog_editions(
    title_id: int = TITLE_ID,
    language: str = LANGUAGE,
    offset: int = Query(default=0, ge=0, le=openlibrary_api.EDITIONS_CAP),
    db: Session = Depends(get_db),
    user: User = Depends(get_current_user),
):
    """A page of a book's editions (EDITIONS_PAGE), those in ``language`` first,
    then the rest, each newest first. A page shorter than EDITIONS_PAGE is the
    last one. Each edition is stored, so it has the Renar ``edition_id``."""
    title = resolve_title(db, title_id)
    if title.media_type != MediaType.book:
        raise HTTPException(status_code=status.HTTP_422_UNPROCESSABLE_CONTENT, detail="Only a book has editions")
    try:
        editions = openlibrary_api.editions(catalog_key(title))
    except OpenLibraryNotFound:
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail=_NOT_FOUND) from None
    page = ordered_editions(editions, language)[offset : offset + EDITIONS_PAGE]
    rows = store_editions(db, title, page)
    db.commit()
    return [edition_out(row) for row in rows]


def _book_title(db: Session, raw: dict) -> Title:
    """The stored title of a book an answer just named, marked seen."""
    title_id = upsert_seen_titles(db, MediaType.book, [raw]).get(raw["openlibrary_work_id"])
    title = db.get(Title, title_id) if title_id is not None else None
    if title is None:
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail=_NOT_FOUND)
    return title


@router.get("/isbn/{isbn}", response_model=IsbnLookupOut)
def catalog_isbn(
    isbn: str = Path(max_length=20),
    language: str = LANGUAGE,
    db: Session = Depends(get_db),
    user: User = Depends(get_current_user),
):
    """The book and edition an ISBN-10 or ISBN-13 names (hyphens allowed). A
    wrong check digit is a 422 before anything is asked of the book catalog."""
    isbn_13 = normalize_isbn(isbn)
    if isbn_13 is None:
        raise HTTPException(status_code=status.HTTP_422_UNPROCESSABLE_CONTENT, detail=NOT_AN_ISBN)
    try:
        edition = openlibrary_api.edition_by_isbn(isbn_13)
        work_id = edition["openlibrary_work_id"]
        book = openlibrary_api.work(work_id, language) if work_id else None
    except OpenLibraryNotFound:
        book = None
    if book is None:
        _log.info("no book with ISBN %s", isbn_13)
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail=NO_BOOK_WITH_ISBN)
    title = _book_title(db, book)
    row = store_edition(db, title, edition)
    db.commit()
    return {"title": details_answer(db, title, book, user=user), "edition": edition_out(row)}
