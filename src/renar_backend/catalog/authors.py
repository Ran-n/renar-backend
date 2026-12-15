#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 05:27:38.357433
Revised: 2026/12/10 05:27:38.357433

A book's authors (item 72): find or create each ``Author`` and link them to
the book's ``Title`` in Open Library's order.

An author with an Open Library id is that id; one typed by hand is the same
author only by the same name, after trimming and collapsing whitespace
(``uq_author_name_unlinked`` holds one such row per name). Case is kept as
given, since an author's own spelling of their name is part of it.
"""

import logging
import unicodedata
from dataclasses import dataclass

from sqlalchemy.exc import IntegrityError
from sqlalchemy.orm import Session

from ..models import Author, Title, TitleAuthor

_log = logging.getLogger(__name__)


@dataclass(frozen=True)
class AuthorSpec:
    """One author as a caller names them: Open Library's id when known, and the name."""

    name: str
    openlibrary_author_id: str | None = None


def clean_author_name(name: str) -> str:
    """The name as stored and compared: NFC, trimmed, single-spaced, at most 300 characters."""
    return " ".join(unicodedata.normalize("NFC", name).split())[:300]


def _lookup(db: Session, spec: AuthorSpec) -> Author | None:
    query = db.query(Author)
    if spec.openlibrary_author_id:
        return query.filter(Author.openlibrary_author_id == spec.openlibrary_author_id).first()
    return query.filter(Author.openlibrary_author_id.is_(None), Author.name == spec.name).first()


def find_or_create_author(db: Session, spec: AuthorSpec) -> Author:
    """The author ``spec`` names, created if missing. Race-safe through a
    savepoint, like the genres in catalog/titles.py."""
    found = _lookup(db, spec)
    if found is not None:
        if spec.openlibrary_author_id and found.name != spec.name:
            found.name = spec.name  # the name follows Open Library, like a person's follows TMDB
        return found
    author = Author(name=spec.name, openlibrary_author_id=spec.openlibrary_author_id)
    try:
        with db.begin_nested():
            db.add(author)
    except IntegrityError:
        found = _lookup(db, spec)
        if found is None:  # the savepoint is undone; nothing to return
            raise
        _log.debug("author %r created by a concurrent request", spec.name)
        return found
    return author


def _cleaned(specs: list[AuthorSpec]) -> list[AuthorSpec]:
    """Usable specs only, in order, each author once."""
    seen: set[tuple[str | None, str]] = set()
    result = []
    for spec in specs:
        name = clean_author_name(spec.name)
        key = (spec.openlibrary_author_id, "" if spec.openlibrary_author_id else name)
        if name and key not in seen:
            seen.add(key)
            result.append(AuthorSpec(name, spec.openlibrary_author_id))
    return result


def set_title_authors(db: Session, title: Title, specs: list[AuthorSpec]) -> None:
    """Make ``specs`` the book's authors, in their order. Nothing changes when
    ``specs`` holds no usable author: a book keeps what it has."""
    cleaned = _cleaned(specs)
    if not cleaned:
        return
    authors = list({a.id: a for a in (find_or_create_author(db, s) for s in cleaned)}.values())
    db.flush()
    title.author_links = [TitleAuthor(author_id=a.id, position=i) for i, a in enumerate(authors)]
    db.flush()
