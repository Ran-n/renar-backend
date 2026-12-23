#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/23 13:25:42.342451
Revised: 2026/12/23 14:19:50.136195

The shared catalog title a comment, review or list item of a Renar export names,
found or created the way a library row's is: checked against its catalog, so a
file can't plant its own name on a title others see.
"""

from collections import Counter

from sqlalchemy.orm import Session

from ..catalog.titles import TitleSpec, lock_for_reference
from ..models import MediaType, Title
from . import renar_import_books, renar_import_refs
from .import_limits import title_name, year_value
from .renar_import_run import ImportRun, screen_title


def named_title(db: Session, row: dict, run: ImportRun, *, dropped: Counter[str]) -> Title | None:
    """The row's title, None when the row has no name or no known media type. Locked
    until the transaction ends, so the title cleanup can't delete it before the row
    that names it is written (one it deleted first is None too)."""
    ref, name = renar_import_refs.title_ref(row), title_name(row.get("title"))
    if ref.media_type is None or not name:
        return None
    if ref.media_type == MediaType.book:
        return lock_for_reference(db, renar_import_books.book_title(db, row, name, dropped=dropped))
    spec = TitleSpec(ref.media_type, tmdb_id=ref.tmdb_id, title=name, year=year_value(row.get("year")))
    return lock_for_reference(db, screen_title(db, spec, run))
