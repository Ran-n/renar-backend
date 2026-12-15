#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 05:47:32.900139
Revised: 2026/12/10 09:56:30.237036

What GET /stats reads about a user's books (item 74), beside their entries:
each book's rereads, and the moment of every finished book or film (both
are streak days; films since the owner's decision of 2026-12-10).

A whole-item watch event is written when a book or film starts (status In
progress) and moved to the finishing moment when it is finished
(routers/media.py's _sync_watch_events), so the event of one still in
progress is a start, not a finish. A finish is the event of a finished
book or film, or any reread or rewatch (a non-initial event).
"""

from datetime import datetime

from sqlalchemy import func, or_, select
from sqlalchemy.orm import Session

from ..models import DateOrigin, LibraryEntry, MediaType, Title, WatchEvent, WatchStatus

# The types read as a whole whose finishes are streak days.
FINISHED_TYPES = (MediaType.film, MediaType.book)

_WHOLE_ITEM = (WatchEvent.season.is_(None), WatchEvent.episode.is_(None))


def _user_books(user_id: int):
    return LibraryEntry.user_id == user_id, Title.media_type == MediaType.book


def book_rereads(db: Session, user_id: int) -> dict[int, int]:
    """Entry id -> how many times the book was read again after the first time."""
    rows = db.execute(
        select(WatchEvent.media_item_id, func.count(WatchEvent.id))
        .join(LibraryEntry, WatchEvent.media_item_id == LibraryEntry.id)
        .join(Title, LibraryEntry.title_id == Title.id)
        .where(*_user_books(user_id), *_WHOLE_ITEM, WatchEvent.is_initial.is_not(True))
        .group_by(WatchEvent.media_item_id)
    )
    return {item_id: count for item_id, count in rows}


def whole_item_finishes(db: Session, user_id: int) -> list[tuple[datetime, int | None, DateOrigin | None]]:
    """(watched_at, its own UTC offset, date origin) of every finished book or film."""
    rows = db.execute(
        select(WatchEvent.watched_at, WatchEvent.utc_offset_minutes, WatchEvent.date_origin)
        .join(LibraryEntry, WatchEvent.media_item_id == LibraryEntry.id)
        .join(Title, LibraryEntry.title_id == Title.id)
        .where(
            LibraryEntry.user_id == user_id,
            Title.media_type.in_(FINISHED_TYPES),
            *_WHOLE_ITEM,
            or_(LibraryEntry.status == WatchStatus.completed, WatchEvent.is_initial.is_not(True)),
        )
    )
    return [tuple(row) for row in rows]
