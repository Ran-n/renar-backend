#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 04:45:28.186318
Revised: 2026/12/14 04:45:28.186318

Storing a book's editions (catalog/editions.py): the editions a caller has read
are updated without a lookup each (one query for the batch, however many
changed), and a conflict that survives the retry is logged and raised.
"""

import logging

import pytest
from _catalog_helpers import seed_title
from _query_count import recorded_queries
from sqlalchemy.exc import IntegrityError

from renar_backend.catalog import editions
from renar_backend.database import SessionLocal
from renar_backend.models import MediaType, Title

pytestmark = pytest.mark.regression


def _edition(number: int, page_count: int = 100) -> dict:
    return {
        "openlibrary_edition_id": f"OL{number}M",
        "isbn_13": f"978000000{number:04d}",
        "isbn_10": None,
        "page_count": page_count,
        "publisher": "Press",
        "publish_year": 2000,
        "language": "eng",
        "cover_id": None,
    }


def test_changed_editions_are_updated_in_one_lookup(make_user):
    with SessionLocal() as db:
        title_id = seed_title(db, MediaType.book, openlibrary_work_id="OL1W", title="Many editions")
        editions.store_editions(db, db.get(Title, title_id), [_edition(n) for n in range(20)])
        db.commit()
    with SessionLocal() as db, recorded_queries() as statements:
        rows = editions.store_editions(db, db.get(Title, title_id), [_edition(n, page_count=321) for n in range(20)])
    assert len(rows) == 20 and all(row.page_count == 321 for row in rows)
    lookups = [s for s in statements if s.lstrip().upper().startswith("SELECT") and "FROM editions" in s]
    assert len(lookups) == 1  # the batch's lookup only; each changed row was known from it


def test_a_conflict_that_survives_the_retry_is_logged_and_raised(monkeypatch, caplog):
    with SessionLocal() as db:
        title_id = seed_title(db, MediaType.book, openlibrary_work_id="OL2W", title="Conflicting")

    def conflict(db, title, edition, *, known):
        raise IntegrityError("insert", {}, Exception("duplicate"))

    monkeypatch.setattr(editions, "_row_for", conflict)
    with (
        SessionLocal() as db,
        caplog.at_level(logging.WARNING, logger="renar_backend.catalog.editions"),
        pytest.raises(IntegrityError),
    ):
        editions.store_edition(db, db.get(Title, title_id), _edition(7))
    assert "still conflicts after a retry" in caplog.text
