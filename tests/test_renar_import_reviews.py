#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/23 13:25:44.416446
Revised: 2026/12/23 13:25:44.416446

Reviews through a Renar import (users/renar_import_reviews.py): only a reviewer
gets them back, one already written is kept, and an unusable row is counted.
"""

import pytest
from _race_helpers import commit_elsewhere
from _renar_archive import archive, film, run_import

from renar_backend.constants import REVIEW_TEXT_MAX
from renar_backend.database import SessionLocal
from renar_backend.models import Review, ReviewWhitelist

pytestmark = pytest.mark.regression


@pytest.fixture
def reviewer(alice) -> int:
    commit_elsewhere(ReviewWhitelist(user_id=alice[0]["id"]))
    return alice[0]["id"]


def _reviews() -> list[tuple[str, str, int]]:
    with SessionLocal() as db:
        return [(r.title_ref.title, r.text, r.rating) for r in db.query(Review).order_by(Review.id)]


def test_an_account_that_may_not_write_reviews_gets_none(alice):
    summary = run_import(alice[0]["id"], archive(reviews=[film("Heat", text="Grand", rating=90)]))
    assert _reviews() == []
    assert (summary["reviews"], summary["reviews_skipped"]) == (0, 1)


def test_a_review_already_written_is_kept(reviewer):
    run_import(reviewer, archive(reviews=[film("Heat", text="Grand", rating=90)]))
    summary = run_import(reviewer, archive(reviews=[film("Heat", text="Other", rating=10)]))
    assert _reviews() == [("Heat", "Grand", 90)]
    assert (summary["reviews"], summary["reviews_skipped"]) == (0, 0)


def test_unusable_reviews_are_counted_and_a_long_one_is_cut(reviewer):
    rows = [
        film("Heat", text="", rating=90),
        film("Heat", text="Grand", rating=0),
        film("Heat", text="Grand", rating="90"),
        film("", text="Grand", rating=90),
        7,
        film("Ran", text="x" * (REVIEW_TEXT_MAX + 1), rating=100),
    ]
    summary = run_import(reviewer, archive(reviews=rows))
    assert _reviews() == [("Ran", "x" * REVIEW_TEXT_MAX, 100)]
    assert (summary["reviews"], summary["reviews_skipped"]) == (1, 5)
