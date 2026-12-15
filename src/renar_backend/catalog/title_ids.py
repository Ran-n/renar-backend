#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 20:38:08.973970
Revised: 2026/12/14 04:44:41.134190

Resolving a Renar title id a client holds (item 84). A title merged into
another leaves a redirect (title_redirects), so the old id still reaches the
title that replaced it; an id that was never issued, or whose title was
cleaned up, is a 404 like any missing resource.
"""

from fastapi import HTTPException, status
from sqlalchemy.orm import Session

from ..models import MediaType, Title, TitleRedirect

# The catalog's kind names (item 85) and the stored media types they stand for.
CATALOG_TYPES = {"film": MediaType.film, "series": MediaType.tv_show, "book": MediaType.book}
CATALOG_NAMES = {kind: name for name, kind in CATALOG_TYPES.items()}


def supplier_column(kind: MediaType) -> str:
    """The column that holds a title's catalog key, and that a catalog result is
    keyed by: a book's Open Library work id, a film's or series' TMDB id. The one
    place this rule is written."""
    return "openlibrary_work_id" if kind == MediaType.book else "tmdb_id"


def catalog_key(title: Title) -> int | str:
    """The catalog's own key of a title, which only the backend ever sees (see
    supplier_column). 404 for a title the catalog has no entry for (one a user
    made up)."""
    key = getattr(title, supplier_column(title.media_type))
    if key is None:
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Not found")
    return key


def surviving_title_ids(db: Session, title_ids: list[int]) -> dict[int, int]:
    """Each asked title id -> the id of the title it names now (a merged title's
    old id names its survivor). Ids that name nothing are left out."""
    live = {row[0] for row in db.query(Title.id).filter(Title.id.in_(title_ids)).all()}
    missing = [title_id for title_id in title_ids if title_id not in live]
    merged = {r.old_id: r.new_id for r in db.query(TitleRedirect).filter(TitleRedirect.old_id.in_(missing)).all()}
    return {
        title_id: merged.get(title_id, title_id) for title_id in title_ids if title_id in live or title_id in merged
    }


def resolve_title(db: Session, title_id: int) -> Title:
    """The title ``title_id`` names, following one redirect when it was
    merged away. Redirects are kept flat, so a single hop is enough."""
    title = db.get(Title, title_id)
    if title is None:
        redirect = db.get(TitleRedirect, title_id)
        title = db.get(Title, redirect.new_id) if redirect is not None else None
    if title is None:
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Not found")
    return title
