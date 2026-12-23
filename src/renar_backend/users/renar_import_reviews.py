#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/23 13:25:42.009960
Revised: 2026/12/23 13:25:42.009960

The reviews part of a Renar-export import (reviews.json). Only an account on the
reviewer whitelist gets its reviews back, since only it may write them; one
review per title, and one the account already has is kept as it is. Restored
reviews keep the dates they were written and edited.
"""

from collections import Counter

from sqlalchemy.dialects.postgresql import insert as pg_insert
from sqlalchemy.orm import Session

from ..models import Review
from ..social.reviewers import is_whitelisted_reviewer
from .import_limits import log_dropped, review_text, valid_rating
from .import_readers import written_dates
from .renar_import_run import ImportRun
from .renar_import_titles import named_title


def _import_review(db: Session, row: dict, run: ImportRun, *, dropped: Counter[str]) -> None:
    text, rating = review_text(row.get("text")), valid_rating(row.get("rating"))
    title = named_title(db, row, run, dropped=dropped) if text and rating is not None else None
    if title is None:
        dropped["reviews without a usable title, text or rating"] += 1
        run.summary["reviews_skipped"] += 1
        return
    dates = {column: when for column, when in written_dates(row).items() if when is not None}
    # the user may write one in the app meanwhile: theirs is kept
    added = db.execute(
        pg_insert(Review)
        .values(user_id=run.user_id, title_id=title.id, text=text, rating=rating, **dates)
        .on_conflict_do_nothing(constraint="uq_review_user_title")
        .returning(Review.id)
    ).scalar()
    db.commit()
    if added is not None:
        run.summary["reviews"] += 1


def import_reviews(db: Session, rows: list[dict], run: ImportRun) -> None:
    """Add the export's reviews the account lacks, each committed on its own."""
    run.report(stage="Importing reviews", done=0, total=len(rows))
    dropped: Counter[str] = Counter()
    if rows and not is_whitelisted_reviewer(run.user_id, db):
        dropped["reviews of an account that isn't a reviewer"] += len(rows)
        run.summary["reviews_skipped"] += len(rows)
        rows = []
    for n, row in enumerate(rows, 1):
        _import_review(db, row, run, dropped=dropped)
        run.report(done=n)
    log_dropped(run.user_id, "reviews", dropped)
