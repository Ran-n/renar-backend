#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 02:50:15.551023
Revised: 2026/12/15 10:36:19.465357

The Title at the other end of a Wikidata link (item 75), created when nobody
has it yet: a film or series from TMDB, a book from Open Library. A title
that the supplier no longer knows is dropped, logged at INFO, and the link
is left out; an outage is raised for the caller to decide.
"""

import logging

from fastapi import HTTPException, status
from sqlalchemy.orm import Session

from ..catalog.book_titles import book_title_from_details
from ..catalog.titles import TitleSpec, find_or_create_title, find_title
from ..models import MediaType, Title
from ..openlibrary import openlibrary_api
from ..openlibrary.openlibrary_http import OpenLibraryNotFound
from ..tmdb.tmdb_http import POSTER_BASE, TMDB_KIND, tmdb_get
from ..upstream_fields import fits, text_of

_log = logging.getLogger(__name__)


def tmdb_details(media_type: MediaType, tmdb_id: int, extra: str = "") -> dict | None:
    """TMDB's details (or ``extra`` sub-resource); None when TMDB doesn't know the id."""
    try:
        return tmdb_get(f"/{TMDB_KIND[media_type.value]}/{tmdb_id}{extra}")
    except HTTPException as exc:
        if exc.status_code != status.HTTP_404_NOT_FOUND:
            raise
        _log.info("Wikidata names %s %s, which TMDB doesn't know; dropped", media_type.value, tmdb_id)
        return None


def screen_title(db: Session, media_type: MediaType, tmdb_id: int) -> Title | None:
    """The film's or series' Title, created from TMDB when nobody has it yet."""
    found = find_title(db, TitleSpec(media_type, tmdb_id=tmdb_id))
    if found is not None:
        return found
    data = tmdb_details(media_type, tmdb_id)
    if data is None:
        return None
    name = text_of(data.get("title"), 300) or text_of(data.get("name"), 300)
    if not name:
        _log.info("Wikidata names %s %s, which TMDB has no name for; dropped", media_type.value, tmdb_id)
        return None
    date = text_of(data.get("release_date")) or text_of(data.get("first_air_date")) or ""
    poster_path = text_of(data.get("poster_path"))
    poster = fits(f"{POSTER_BASE}{poster_path}", 500) if poster_path else None  # Title.poster_url's size
    year = int(date[:4]) if date[:4].isascii() and date[:4].isdigit() else None
    return find_or_create_title(db, TitleSpec(media_type, tmdb_id=tmdb_id, title=name, year=year, poster_url=poster))


def book_title(db: Session, work_id: str) -> Title | None:
    """The book's Title, created from Open Library when nobody has it yet;
    None when Open Library has no such work."""
    found = find_title(db, TitleSpec(MediaType.book, openlibrary_work_id=work_id))
    if found is not None:
        return found
    try:
        return book_title_from_details(db, openlibrary_api.work(work_id))
    except OpenLibraryNotFound:
        _log.info("Wikidata names Open Library work %s, which Open Library doesn't know; dropped", work_id)
        return None
