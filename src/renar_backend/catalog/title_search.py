#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/15 01:37:11.872427
Revised: 2026/12/15 01:37:11.872427

The local-library title searches: the fallbacks for the catalog's search,
trending and popular answers when TMDB is unreachable. They read the shared
Titles that users have in a library, so the answers are the titles the app
already knows, ranked by what people track.
"""

from sqlalchemy import exists
from sqlalchemy import func as db_func
from sqlalchemy.orm import Session

from ..models import LibraryEntry, MediaType, Title
from .titles import escape_like


def search_local_titles(db: Session, media_type: MediaType, query: str, *, limit: int = 10) -> list[Title]:
    """Fallback for /catalog/search when TMDB is unreachable: substring match
    against titles someone has in a library (tmdb_id required — these feed
    the same add/detail flow as live TMDB results, which key off it). Stub
    rows that only an answer showed (item 84) are left out."""
    return (
        db.query(Title)
        .filter(
            Title.media_type == media_type,
            Title.tmdb_id.isnot(None),
            Title.title.ilike(f"%{escape_like(query)}%", escape="\\"),
            exists().where(LibraryEntry.title_id == Title.id),
        )
        .order_by(Title.title)
        .limit(limit)
        .all()
    )


def popular_local_titles(db: Session, media_type: MediaType, limit: int = 20) -> list[Title]:
    """Fallback for /catalog/trending and /catalog/popular when TMDB is
    unreachable: titles ranked by how many users have added them, since
    there's no TMDB popularity score to fall back on locally."""
    return (
        db.query(Title)
        .join(LibraryEntry, LibraryEntry.title_id == Title.id)
        .filter(Title.media_type == media_type, Title.tmdb_id.isnot(None))
        .group_by(Title.id)
        .order_by(db_func.count(LibraryEntry.id).desc())
        .limit(limit)
        .all()
    )
