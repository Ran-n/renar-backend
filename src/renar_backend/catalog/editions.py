#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 06:05:47.493554
Revised: 2026/12/14 04:44:42.020985

Each reader's edition of a book (item 76): the app-language map, the rule
that guesses an edition when a book is added, the order the editions list
is shown in, and storing an edition (one row per Open Library edition,
shared by its readers).

The guess: among the work's editions in the app language that have a page
count, the one published most recently, preferring one with a cover on a
tie; the newest is the one most likely on sale and in hands today. With
none in that language, the same rule over the English editions; with none
there either, no edition (the title's page count applies). Never a third
language: a reader of Galician is far likelier to hold an English copy than
the newest Romanian one (owner's decision, 2026-12-10).
"""

import logging

from sqlalchemy.exc import IntegrityError
from sqlalchemy.orm import Session

from ..models import Edition, Title

_log = logging.getLogger(__name__)

# The app's languages as Open Library's MARC language codes.
APP_LANGUAGE_TO_MARC = {"en": "eng", "es": "spa", "gl": "glg", "pt": "por", "eo": "epo"}

_STORED_FIELDS = ("isbn_13", "isbn_10", "page_count", "publisher", "publish_year", "language", "cover_id")


def marc_language(app_language: str | None) -> str | None:
    return APP_LANGUAGE_TO_MARC.get(app_language or "")


def _newest(editions: list[dict]) -> dict | None:
    """The most recently published, a cover breaking a tie; None for none."""
    return max(editions, key=lambda e: (e["publish_year"] or 0, e["cover_id"] is not None), default=None)


# The one language a guess falls back to when the reader's has no edition.
FALLBACK_MARC = "eng"


def guess_edition(editions: list[dict], app_language: str | None) -> dict | None:
    """The edition a reader of ``app_language`` most likely has (see the module docstring)."""
    with_pages = [e for e in editions if e["page_count"]]
    for language in (marc_language(app_language), FALLBACK_MARC):
        found = _newest([e for e in with_pages if language and e["language"] == language])
        if found is not None:
            return found
    return None


def ordered_editions(editions: list[dict], app_language: str | None) -> list[dict]:
    """Editions in ``app_language`` first, then the rest, each newest first."""
    language = marc_language(app_language)
    return sorted(
        editions,
        key=lambda e: (e["language"] != language, -(e["publish_year"] or 0), e["openlibrary_edition_id"]),
    )


def _row_for(db: Session, title: Title, edition: dict, *, known: Edition | None) -> Edition:
    """The edition's row: ``known`` when the caller has it, else the stored one, else a new row."""
    row = known
    if row is None:
        row = db.query(Edition).filter(Edition.openlibrary_edition_id == edition["openlibrary_edition_id"]).first()
    if row is None:
        row = Edition(title_id=title.id, openlibrary_edition_id=edition["openlibrary_edition_id"])
        db.add(row)
    for field in _STORED_FIELDS:
        setattr(row, field, edition[field])
    return row


def _store_again(db: Session, title: Title, edition: dict) -> Edition:
    """The second attempt of store_edition: it looks the row up again. A conflict
    that survives it is logged and raised, never swallowed."""
    try:
        with db.begin_nested():
            row = _row_for(db, title, edition, known=None)
            db.flush()
    except IntegrityError as exc:
        _log.warning("edition %s still conflicts after a retry: %r", edition["openlibrary_edition_id"], exc)
        raise
    return row


def store_edition(db: Session, title: Title, edition: dict, *, known: Edition | None = None) -> Edition:
    """The edition's row, created or brought up to date from Open Library.
    An ISBN-13 another edition already holds stays with that one: this one
    is stored without it (Open Library has a few duplicated records). ``known``
    is the stored row when the caller has read it already."""
    try:
        with db.begin_nested():
            row = _row_for(db, title, edition, known=known)
            db.flush()
    except IntegrityError:
        # Either a concurrent request stored this very edition first (its row
        # is found now and keeps the ISBN), or another edition holds the ISBN.
        isbn = edition["isbn_13"]
        holder = (
            None if isbn is None else db.query(Edition.openlibrary_edition_id).filter(Edition.isbn_13 == isbn).scalar()
        )
        if holder is not None and holder != edition["openlibrary_edition_id"]:
            _log.info("ISBN %s already names edition %s; %s stored without it", edition["isbn_13"], holder, edition)
            edition = edition | {"isbn_13": None}
        else:
            _log.info("edition %s stored by a concurrent request; looked up again", edition["openlibrary_edition_id"])
        row = _store_again(db, title, edition)
    return row


def _unchanged(row: Edition, edition: dict) -> bool:
    return all(getattr(row, field) == edition[field] for field in _STORED_FIELDS)


def store_editions(db: Session, title: Title, editions: list[dict]) -> list[Edition]:
    """``store_edition`` for each of ``editions``, in order. The editions already
    stored unchanged are read in one query and not written again, so a page
    everyone has seen costs one query however long it is."""
    keys = [edition["openlibrary_edition_id"] for edition in editions]
    held = {}
    if keys:
        held = {
            row.openlibrary_edition_id: row
            for row in db.query(Edition).filter(Edition.openlibrary_edition_id.in_(keys))
        }
    rows = []
    for edition in editions:
        row = held.get(edition["openlibrary_edition_id"])
        if row is not None and _unchanged(row, edition):
            rows.append(row)
        else:
            rows.append(store_edition(db, title, edition, known=row))
    return rows
