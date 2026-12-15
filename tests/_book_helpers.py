#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 19:55:02.181115
Revised: 2026/12/10 19:58:43.838572

Book helpers for the item 85 tests: a book the catalog has seen, named by its
Renar title id the way a client names it. ``book_title_id`` upserts the stub
the same way a search answer does (catalog/title_seen.py).
"""

from renar_backend.catalog.title_seen import upsert_seen_titles
from renar_backend.database import SessionLocal
from renar_backend.models import MediaType, Title

WORK = "OL66554W"


def only_result(body: list) -> dict:
    """The one row of a list answer, with its Renar id checked."""
    assert len(body) == 1, body
    assert isinstance(body[0]["id"], int)
    return body[0]


def book_title_id(work_id: str = WORK, *, title: str = "Pride and Prejudice", page_count: int | None = None) -> int:
    """The Renar id of a book the catalog has seen (its stub). ``page_count``
    stands for what a details answer already filled in, so the add reads it."""
    with SessionLocal() as db:
        title_id = upsert_seen_titles(db, MediaType.book, [{"openlibrary_work_id": work_id, "title": title}])[work_id]
        if page_count is not None:
            db.get(Title, title_id).page_count = page_count
            db.commit()
    return title_id
