#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/29 23:01:45.313110
Revised: 2026/12/14 18:06:26.386307

Which title a request names (item 85): a catalog title by its Renar title id,
the id every answer carries, or, for a title the catalog doesn't know, its
media type and its name. Shared by the routes that address a title this way
(ratings, reviews, comments, list items), so every one of them refuses the
same missing parts the same way. A title id the backend never issued, or
whose title was cleaned up, is a 404 (resolve_title, item 84).
"""

from dataclasses import dataclass
from typing import Annotated

from fastapi import HTTPException, Query, status
from sqlalchemy.orm import Session

from ..catalog.title_ids import resolve_title
from ..catalog.titles import TitleSpec, find_or_create_title, find_title, lock_for_reference
from ..models import MediaType, Title
from ..schemas import PG_INT32_MAX


@dataclass(frozen=True)
class TitleQuery:
    """Which title a request is about. A dataclass so an endpoint takes one
    parameter object (FastAPI reads the fields as query parameters)."""

    title_id: Annotated[int | None, Query(ge=1, le=PG_INT32_MAX)] = None
    media_type: MediaType | None = None
    title: Annotated[str | None, Query(min_length=1, max_length=300)] = None


def _unprocessable(detail: str) -> HTTPException:
    return HTTPException(status_code=status.HTTP_422_UNPROCESSABLE_CONTENT, detail=detail)


def _named_by_text(where) -> TitleSpec:
    """The spec of a title the catalog doesn't know, named by its type and name."""
    if where.media_type is None or not where.title:
        raise _unprocessable("Provide title_id, or media_type and title")
    return TitleSpec(where.media_type, title=where.title)


def find_named_title(db: Session, where) -> Title | None:
    """The title a request names, None when nobody has made it yet (a
    text-named title). ``where`` is a TitleQuery or a request body. A title
    id of another media type than the request's is a 422, as on the writes."""
    if where.title_id is not None:
        title_row = resolve_title(db, where.title_id)
        check_media_type(title_row, where.media_type)
        return title_row
    return find_title(db, _named_by_text(where))


def check_media_type(title_row: Title, media_type: MediaType | None) -> None:
    """422 when a title id names a title of another media type than the request's."""
    if media_type is not None and title_row.media_type != media_type:
        raise _unprocessable("That title is of another media type")


def locked_title_for_reference(db: Session, title_id: int) -> Title:
    """The title ``title_id`` names, locked for the reference the request writes
    (lock_for_reference); 404 when the title cleanup deleted it first."""
    title_row = lock_for_reference(db, resolve_title(db, title_id))
    if title_row is None:
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Not found")
    return title_row


def find_or_create_named_title(db: Session, where) -> Title:
    """The title a request names, a text-named one created when it is new."""
    if where.title_id is not None:
        title_row = locked_title_for_reference(db, where.title_id)
        check_media_type(title_row, where.media_type)
        return title_row
    return find_or_create_title(db, _named_by_text(where))
