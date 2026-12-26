#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 05:58:09.812664
Revised: 2026/12/26 03:30:40.007831

A book's shared Title from Open Library's details (items 73, 75, 83): the
one place that turns a work's details (openlibrary/mapping.py's shape) into
the TitleSpec that creates its Title, and fills what an existing one lacks.

``book_title_for`` is what POST /media and the Renar import use: the Title
of a work is filled from Open Library, not from the caller's values, so no
request or file can plant a wrong title, author or page count on a Title
every reader of that work shares (as TMDB-linked titles are filled from
TMDB). While Open Library is down, the caller's values stand in as a stub
(name and identifiers only, no author, page count or genres), logged at
WARNING, so adding still works; the next add or details call completes it.
"""

import logging

from sqlalchemy import update
from sqlalchemy.orm import Session

from ..models import MediaType, Title
from ..openlibrary import openlibrary_api
from ..openlibrary.openlibrary_http import OpenLibraryUnavailable
from .authors import AuthorSpec, set_title_authors
from .titles import TitleSpec, find_or_create_title, find_title, lock_for_reference, resolve_genres

_log = logging.getLogger(__name__)


def open_library_spec(details: dict) -> TitleSpec:
    """The TitleSpec of a work's details, as Open Library gives them."""
    return TitleSpec(
        MediaType.book,
        openlibrary_work_id=details["openlibrary_work_id"],
        title=details["title"],
        year=details["year"],
        poster_url=details["poster_url"],
        page_count=details["page_count"],
        genres=details.get("genres"),
        authors=tuple(AuthorSpec(a["name"], a["openlibrary_author_id"]) for a in details["authors"]),
    )


def _work_name(details: dict) -> str | None:
    """Open Library's name for the work; None when it has none (the work id then stands in for it)."""
    name = details["title"]
    return name if name and name != details["openlibrary_work_id"] else None


def named_as_stored(db: Session, title: Title, details: dict) -> dict:
    """``details`` for the page of ``title``, whose stored name becomes Open Library's where it was
    another: an import may have named the work while Open Library was down. A work Open Library has
    no name for keeps the stored one. Commits when it writes."""
    name = _work_name(details)
    if name is None:
        return details | {"title": title.title}
    if name != title.title:
        db.execute(update(Title).where(Title.id == title.id).values(title=name))
        db.commit()
    return details


def fill_book_gaps(db: Session, title: Title, details: dict) -> None:
    """Give a book's Title what Open Library knows and it still lacks (one
    named first by a comment or a list has only its name), and Open Library's
    name for the work: the stored one may be what an import's file called it."""
    title.title = _work_name(details) or title.title
    for field in ("year", "poster_url", "page_count", "overview"):
        if getattr(title, field) is None and details.get(field) is not None:
            setattr(title, field, details[field])
    if not title.author_links:
        set_title_authors(db, title, [AuthorSpec(a["name"], a["openlibrary_author_id"]) for a in details["authors"]])
    if not title.genre_rows and details.get("genres"):
        title.genre_rows = resolve_genres(db, details["genres"])


def book_title_from_details(db: Session, details: dict) -> Title:
    """The work's Title, created from its details when nobody has it yet."""
    title = find_or_create_title(db, open_library_spec(details))
    fill_book_gaps(db, title, details)
    return title


def book_title_for(db: Session, spec: TitleSpec) -> Title:
    """The shared Title of the book ``spec`` names: created from Open Library
    for the first reader of a work, completed from it when a comment or a
    list named the work first. Raises OpenLibraryNotFound for a work Open
    Library doesn't know: nothing would identify the book."""
    if spec.openlibrary_work_id is None:
        return find_or_create_title(db, spec)
    existing = lock_for_reference(db, find_title(db, spec))
    if existing is not None and (existing.author_links or existing.page_count):
        return existing
    try:
        details = openlibrary_api.work(spec.openlibrary_work_id)
    except OpenLibraryUnavailable:
        _log.warning(
            "Open Library unavailable while adding work %s; kept the caller's values as a stub until it answers",
            spec.openlibrary_work_id,
        )
        # Name and work id only: fill_book_gaps replaces the name and fills only empty
        # fields, so any other value of the caller's would stay on the shared Title for good.
        stub = TitleSpec(MediaType.book, openlibrary_work_id=spec.openlibrary_work_id, title=spec.title)
        return existing or find_or_create_title(db, stub)
    if existing is None:
        return book_title_from_details(db, details)
    fill_book_gaps(db, existing, details)
    return existing
