#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 04:45:27.952100
Revised: 2026/12/14 04:45:27.952100

Folding a stub book into the work it now answers as (routers/_catalog_answers.py
_fold_into) when the merge collides: the collision is logged and the stub stays
unmerged, so the answer is still served and the request isn't a 500.
"""

import logging

import pytest
from _catalog_helpers import seed_title
from sqlalchemy.exc import IntegrityError

from renar_backend.database import SessionLocal
from renar_backend.models import MediaType, Title
from renar_backend.routers import _catalog_answers

pytestmark = pytest.mark.regression


def test_a_merge_that_collides_is_logged_and_the_stub_stays(monkeypatch, caplog):
    with SessionLocal() as db:
        stub = seed_title(db, MediaType.book, openlibrary_work_id="OL1W", title="Old work")
        winner = seed_title(db, MediaType.book, openlibrary_work_id="OL2W", title="New work")

    def collide(db, *, loser, winner):
        raise IntegrityError("merge", {}, Exception("unique collision"))

    monkeypatch.setattr(_catalog_answers, "merge_titles", collide)
    with SessionLocal() as db, caplog.at_level(logging.WARNING, logger="renar_backend.routers._catalog_answers"):
        _catalog_answers._fold_into(db, db.get(Title, stub), winner)
    assert "kept unmerged" in caplog.text
    with SessionLocal() as db:
        assert db.get(Title, stub) is not None
