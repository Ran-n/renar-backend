#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 04:45:29.274423
Revised: 2026/12/14 04:45:29.274423

The daily edition guess (books_periodic.guess_missing_editions) reads each
entry's title in the run's own query, not one query per entry.
"""

import pytest
from _catalog_helpers import seed_title
from _query_count import recorded_queries

from renar_backend import books_periodic
from renar_backend.database import SessionLocal
from renar_backend.models import LibraryEntry, MediaType

pytestmark = pytest.mark.regression


def test_guessing_reads_each_entry_title_without_a_query_per_entry(make_user, monkeypatch):
    user, _ = make_user("ana")
    with SessionLocal() as db:
        for number in range(1, 4):
            title_id = seed_title(db, MediaType.book, openlibrary_work_id=f"OL{number}W", title=f"Book {number}")
            db.add(LibraryEntry(user_id=user["id"], title_id=title_id))
        db.commit()
    seen: list[str] = []

    def guess(db, item, language):
        seen.append(item.title_ref.openlibrary_work_id)
        return True

    monkeypatch.setattr(books_periodic, "guess_for", guess)
    with SessionLocal() as db, recorded_queries() as statements:
        assert books_periodic.guess_missing_editions(db) == 3
    assert sorted(seen) == ["OL1W", "OL2W", "OL3W"]
    one_title_at_a_time = [s for s in statements if "FROM titles" in s and "titles.id = " in s]
    assert one_title_at_a_time == []
