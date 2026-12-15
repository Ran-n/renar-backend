#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 05:41:49.005830
Revised: 2026/12/10 06:16:40.755610

Adding a book to the library (items 73, 85): the request body as a TitleSpec,
resolved by catalog/book_titles.py's book_title_for (filled from Open
Library, the body's values only while it is down). The book is the catalog
title the body names by its Renar id, or a book the catalog doesn't know.
"""

import logging

from fastapi import HTTPException, status
from sqlalchemy.orm import Session

from ..catalog.authors import AuthorSpec
from ..catalog.book_titles import book_title_for
from ..catalog.titles import TitleSpec
from ..models import MediaType, Title
from ..openlibrary.openlibrary_http import OpenLibraryNotFound
from ..schemas import LibraryEntryCreate

_log = logging.getLogger(__name__)


def _body_spec(data: LibraryEntryCreate, named: Title | None) -> TitleSpec:
    return TitleSpec(
        MediaType.book,
        openlibrary_work_id=named.openlibrary_work_id if named is not None else None,
        title=data.title or (named.title if named is not None else None),
        year=data.year,
        poster_url=data.poster_url,
        page_count=data.page_count,
        genres=data.genres,
        authors=tuple(AuthorSpec(a.name, None) for a in data.authors or ()),
    )


def book_title(db: Session, data: LibraryEntryCreate, named: Title | None) -> Title:
    """The shared Title of the book ``data`` adds (catalog/book_titles.py): the
    catalog title it names, or the book by its name. A work Open Library doesn't
    know is a 404."""
    try:
        return book_title_for(db, _body_spec(data, named))
    except OpenLibraryNotFound:
        _log.info("POST /media named Open Library work %s, which doesn't exist", named.openlibrary_work_id)
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Not found") from None
