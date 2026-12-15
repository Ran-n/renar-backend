#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 03:19:03.935245
Revised: 2026/12/14 03:19:03.935245

A book whose Open Library work has been merged into another (catalog slice):
its details answer as the work it now is, so the stored title is merged onto
that work's title. One row remains, the old id redirects to it, and a reader's
library entry moves with it. A work that answers under its own key is left alone.
"""

import pytest
from _catalog_helpers import seed_title

from renar_backend.catalog.title_ids import resolve_title
from renar_backend.database import SessionLocal
from renar_backend.models import LibraryEntry, MediaType, Title, TitleRedirect
from renar_backend.openlibrary import openlibrary_api

pytestmark = pytest.mark.regression


def _work_answering_as(work_id: str):
    def work(_requested, lang="en"):
        return {
            "openlibrary_work_id": work_id,
            "title": "The work",
            "year": None,
            "authors": [],
            "page_count": None,
            "poster_url": None,
            "overview": None,
            "genres": [],
        }

    return work


def _tracked_book(user_id: int) -> int:
    with SessionLocal() as db:
        title_id = seed_title(db, MediaType.book, openlibrary_work_id="OL1W", title="The old work")
        db.add(LibraryEntry(user_id=user_id, title_id=title_id))
        db.commit()
    return title_id


def test_a_redirected_work_merges_the_stored_title_into_its_target(client, alice, monkeypatch):
    user, headers = alice
    old_id = _tracked_book(user["id"])
    monkeypatch.setattr(openlibrary_api, "work", _work_answering_as("OL2W"))
    response = client.get(f"/catalog/{old_id}", headers=headers)
    assert response.status_code == 200
    new_id = response.json()["id"]
    assert new_id != old_id
    with SessionLocal() as db:
        assert db.get(Title, old_id) is None
        assert db.get(TitleRedirect, old_id).new_id == new_id
        assert resolve_title(db, old_id).id == new_id
        assert db.get(Title, new_id).openlibrary_work_id == "OL2W"
        assert db.query(Title).filter(Title.openlibrary_work_id.in_(["OL1W", "OL2W"])).count() == 1
        assert db.query(LibraryEntry).filter(LibraryEntry.user_id == user["id"]).one().title_id == new_id


def test_a_work_answering_under_its_own_key_keeps_its_title(client, alice, monkeypatch):
    user, headers = alice
    old_id = _tracked_book(user["id"])
    monkeypatch.setattr(openlibrary_api, "work", _work_answering_as("OL1W"))
    response = client.get(f"/catalog/{old_id}", headers=headers)
    assert response.json()["id"] == old_id
    with SessionLocal() as db:
        assert db.get(Title, old_id).openlibrary_work_id == "OL1W"
        assert db.get(TitleRedirect, old_id) is None
