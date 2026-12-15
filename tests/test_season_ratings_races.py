#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 04:25:33.033116
Revised: 2026/12/15 03:49:14.426820

Season ratings under concurrent writes: a first rating racing another worker's
insert, a racing clear, and constraint failures that are not duplicates.
"""

import pytest
from _race_helpers import unique_violation
from _season_helpers import _EpisodeRef, _episodes, _rate, _SeasonRef, _watch, make_show
from sqlalchemy.exc import IntegrityError
from sqlalchemy.orm import Session

from renar_backend.database import SessionLocal
from renar_backend.models import SeasonRating

pytestmark = pytest.mark.regression


@pytest.fixture
def show(client, alice):
    return make_show(client, alice)


def test_concurrent_first_rating_updates_instead_of_failing(client, show, monkeypatch):
    """Two first ratings racing: the loser's INSERT hits the unique
    constraint and its grade is applied to the winner's row (200, no 500).
    The rating holds the entry's lock until its commit, so a second worker's
    insert (which needs the entry's key) can only land after the loser has
    rolled back: the race is staged at that point."""
    item, headers = show
    _watch(client, headers, _EpisodeRef(item["id"], 1, 1))
    _watch(client, headers, _EpisodeRef(item["id"], 1, 2))
    original_commit = Session.commit
    raced = []

    def patched_commit(self):
        if not raced and any(isinstance(obj, SeasonRating) for obj in self.new):
            raced.append(True)
            self.rollback()  # ends the loser's transaction and its entry lock
            other = SessionLocal()
            try:
                other.add(SeasonRating(media_item_id=item["id"], season=1, rating=10))
                original_commit(other)
            finally:
                other.close()
            raise unique_violation("uq_item_season_rating")
        return original_commit(self)

    monkeypatch.setattr(Session, "commit", patched_commit)
    r = _rate(client, headers, _SeasonRef(item["id"], 1), rating=77)
    assert r.status_code == 200, r.text
    assert r.json() == {"season": 1, "rating": 77}
    monkeypatch.undo()
    assert _episodes(client, headers, item["id"])["season_ratings"] == [{"season": 1, "rating": 77}]


def test_first_rating_racing_a_set_then_clear_asks_to_retry(client, show, monkeypatch):
    """The loser of a race finds the winner's row already cleared again:
    there is nothing to update, so it answers 409 (not a 500) and stores
    nothing."""
    item, headers = show
    _watch(client, headers, _EpisodeRef(item["id"], 1, 1))
    _watch(client, headers, _EpisodeRef(item["id"], 1, 2))
    original_commit = Session.commit

    def patched_commit(self):
        if any(isinstance(obj, SeasonRating) for obj in self.new):
            raise unique_violation("uq_item_season_rating")
        return original_commit(self)

    monkeypatch.setattr(Session, "commit", patched_commit)
    r = _rate(client, headers, _SeasonRef(item["id"], 1), rating=77)
    assert r.status_code == 409
    assert r.json()["detail"] == "Try again"
    monkeypatch.undo()
    assert _episodes(client, headers, item["id"])["season_ratings"] == []


def test_other_constraint_failure_on_a_season_rating_is_logged_and_raised(client, show, monkeypatch, caplog):
    """Only a duplicate on uq_item_season_rating is absorbed. Any other
    constraint failure is logged by constraint name and re-raised (no 200)."""
    item, headers = show
    _watch(client, headers, _EpisodeRef(item["id"], 1, 1))
    _watch(client, headers, _EpisodeRef(item["id"], 1, 2))
    original_commit = Session.commit

    def patched_commit(self):
        if any(isinstance(obj, SeasonRating) for obj in self.new):
            raise unique_violation("some_other_constraint")
        return original_commit(self)

    monkeypatch.setattr(Session, "commit", patched_commit)
    with caplog.at_level("ERROR"), pytest.raises(IntegrityError):
        _rate(client, headers, _SeasonRef(item["id"], 1), rating=77)
    monkeypatch.undo()
    assert "constraint some_other_constraint" in caplog.text
    assert _episodes(client, headers, item["id"])["season_ratings"] == []


def test_rating_constraint_in_the_table(client, show):
    item, _ = show
    db = SessionLocal()
    try:
        db.add(SeasonRating(media_item_id=item["id"], season=1, rating=101))
        with pytest.raises(IntegrityError):
            db.commit()
    finally:
        db.rollback()
        db.close()
