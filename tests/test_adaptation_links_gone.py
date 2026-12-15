#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 18:51:08.262535
Revised: 2026/12/14 18:51:08.262535

Storing Wikidata's links (item 6): a title found for a link can be deleted by
the title cleanup before the link is written. Its link is left out, not an
IntegrityError, and the title is not marked checked; a book or screen deleted
meanwhile is a 404.
"""

import pytest
from _catalog_helpers import seed_title
from fastapi import HTTPException

from renar_backend.database import SessionLocal
from renar_backend.models import MediaType, Title, TitleAdaptation
from renar_backend.wikidata import adaptations
from renar_backend.wikidata.adaptations import _Links

pytestmark = pytest.mark.regression


def _three_titles() -> tuple[int, int, int]:
    """A book, a film it is adapted into, and a film that is then deleted."""
    with SessionLocal() as db:
        book = seed_title(db, MediaType.book, openlibrary_work_id="OL9W", title="The Book")
        screen = seed_title(db, MediaType.film, tmdb_id=9, title="The Screen")
        gone = seed_title(db, MediaType.film, tmdb_id=10, title="The Deleted")
    return book, screen, gone


def _delete(title_id: int) -> None:
    with SessionLocal() as db:
        db.delete(db.get(Title, title_id))
        db.commit()


def test_a_link_to_a_title_deleted_since_it_was_found_is_left_out_and_not_stamped():
    book, screen, gone = _three_titles()
    _delete(gone)
    links = _Links([(book, screen, "direct"), (book, gone, "direct")], prune=False)
    with SessionLocal() as db:
        complete = adaptations._store(db, links, db.get(Title, book), stamp=True)
    assert complete is False
    with SessionLocal() as db:
        stored = [(row.source_title_id, row.adaptation_title_id) for row in db.query(TitleAdaptation)]
        assert stored == [(book, screen)]
        assert db.get(Title, book).adaptations_checked_at is None


def test_the_owner_deleted_before_its_links_are_stored_is_404():
    book, screen, _ = _three_titles()
    links = _Links([(book, screen, "direct")], prune=False)
    with SessionLocal() as db:
        owner = db.get(Title, book)  # loaded before the cleanup deletes it
        _delete(book)
        with pytest.raises(HTTPException) as caught:
            adaptations._store(db, links, owner, stamp=True)
    assert caught.value.status_code == 404


def test_links_to_titles_still_there_are_stored_and_the_title_is_stamped():
    book, screen, _ = _three_titles()
    links = _Links([(book, screen, "direct")], prune=False)
    with SessionLocal() as db:
        assert adaptations._store(db, links, db.get(Title, book), stamp=True) is True
    with SessionLocal() as db:
        assert db.query(TitleAdaptation).count() == 1
        assert db.get(Title, book).adaptations_checked_at is not None
