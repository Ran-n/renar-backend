#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 03:35:38.479208
Revised: 2026/12/14 18:47:03.640215

Relinking an unmatched library entry (PATCH /media/{id} with a title_id), for films and
shows (TMDB) and for books (Open Library). Regression: a book could never be relinked (every
answer was "not a catalog match", since the check looked for a TMDB id a book never has), and
the relink of a film carried a branch that could not run, because the picked title already
holds the TMDB id it would have looked up.
"""

import pytest
from _book_helpers import book_title_id
from _catalog_helpers import catalog_title_id, seed_title
from _edition_helpers import open_library_editions, store_editions
from _race_helpers import commit_elsewhere
from sqlalchemy import event, false

from renar_backend.database import RequestSessionLocal, SessionLocal
from renar_backend.models import LibraryEntry, MediaType

pytestmark = pytest.mark.regression


def _add(client, headers, body: dict) -> dict:
    r = client.post("/media", json=body, headers=headers)
    assert r.status_code == 201, r.text
    return r.json()


def _title_id(entry_id: int) -> int:
    with SessionLocal() as db:
        return db.get(LibraryEntry, entry_id).title_id


def _relink(client, headers, entry_id: int, *, title_id: int):
    return client.patch(f"/media/{entry_id}", json={"title_id": title_id}, headers=headers)


def test_an_unmatched_film_moves_onto_the_catalog_title(client, alice, fake_tmdb):
    _, headers = alice
    entry = _add(client, headers, {"media_type": "film", "title": "Raw Import Name"})
    picked = catalog_title_id("film", 680, "Pulp Fiction")

    r = _relink(client, headers, entry["id"], title_id=picked)

    assert r.status_code == 200, r.text
    assert _title_id(entry["id"]) == picked
    assert fake_tmdb.calls == ["/movie/680"]  # the picked title's details, refreshed best-effort as an add does


def test_an_unmatched_book_moves_onto_an_open_library_title(client, alice):
    _, headers = alice
    entry = _add(client, headers, {"media_type": "book", "title": "Raw Book Name"})
    picked = book_title_id("OL15165350W", title="Pride and Prejudice")

    r = _relink(client, headers, entry["id"], title_id=picked)

    assert r.status_code == 200, r.text
    assert _title_id(entry["id"]) == picked


def test_a_book_that_already_has_its_match_cannot_be_relinked(client, alice):
    """Regression: the "already linked" test looked only at the TMDB id, which a book never has,
    so an already-matched book was treated as unmatched."""
    _, headers = alice
    entry = _add(client, headers, {"media_type": "book", "title": "Linked", "title_id": book_title_id("OL1W")})
    other = book_title_id("OL2W", title="Another")

    r = _relink(client, headers, entry["id"], title_id=other)

    assert (r.status_code, r.json()["detail"]) == (422, "Entry is already linked to a catalog title")
    assert _title_id(entry["id"]) != other


def test_a_book_relinked_onto_a_title_without_a_match_is_422(client, alice):
    _, headers = alice
    entry = _add(client, headers, {"media_type": "book", "title": "Raw Book Name"})
    with SessionLocal() as db:
        named_id = seed_title(db, MediaType.book, title="Only A Name")

    r = _relink(client, headers, entry["id"], title_id=named_id)

    assert (r.status_code, r.json()["detail"]) == (422, "That title is not a catalog match for this entry")


def test_a_book_relinked_onto_a_book_the_reader_already_has_is_409(client, alice):
    _, headers = alice
    _add(client, headers, {"media_type": "book", "title": "Mine", "title_id": book_title_id("OL3W")})
    entry = _add(client, headers, {"media_type": "book", "title": "Raw Book Name"})
    picked = book_title_id("OL3W")

    r = _relink(client, headers, entry["id"], title_id=picked)

    assert r.status_code == 409
    assert "remove one of the two duplicate entries" in r.json()["detail"]


def test_a_relinked_book_gets_an_edition_guess_as_an_added_book_does(client, alice, fake_openlibrary):
    """Regression: the relink moved a book onto its work but left it without an edition."""
    _, headers = alice
    open_library_editions(fake_openlibrary)
    store_editions(client, headers)
    entry = _add(client, headers, {"media_type": "book", "title": "Raw Book Name"})

    r = _relink(client, headers, entry["id"], title_id=book_title_id())

    assert r.status_code == 200, r.text
    assert r.json()["edition"] is not None and r.json()["edition_source"] == "guess"


def test_relink_racing_a_concurrent_add_of_the_same_title_is_409(client, alice):
    """Another request adds the picked title after our duplicate check ran: the
    relink's write hits uq_user_title, and the answer is the 409 a duplicate
    gets, not a 500. The check itself is blanked for this request's second
    LibraryEntry read (the first is the entry lookup)."""
    user, headers = alice
    picked = book_title_id("OL3W")
    entry = _add(client, headers, {"media_type": "book", "title": "Raw Book Name"})
    commit_elsewhere(LibraryEntry(user_id=user["id"], title_id=picked))
    reads = []

    def _blank_duplicate_check(state):
        if state.is_select and LibraryEntry in [d.get("entity") for d in state.statement.column_descriptions]:
            reads.append(1)
            if len(reads) == 2:
                state.statement = state.statement.where(false())

    event.listen(RequestSessionLocal, "do_orm_execute", _blank_duplicate_check)
    try:
        r = _relink(client, headers, entry["id"], title_id=picked)
    finally:
        event.remove(RequestSessionLocal, "do_orm_execute", _blank_duplicate_check)

    assert r.status_code == 409, r.text
    assert "already have this title" in r.json()["detail"]


def test_relink_onto_a_title_the_cleanup_took_first_is_404(client, alice, fake_tmdb, monkeypatch):
    """The title cleanup deleted the picked title before the relink locked it (lock_for_reference
    finds nothing): the answer is the 404 of a title that is gone, not a foreign key failure."""
    _, headers = alice
    entry = _add(client, headers, {"media_type": "film", "title": "Raw Import Name"})
    picked = catalog_title_id("film", 680, "Pulp Fiction")
    monkeypatch.setattr("renar_backend.routers.title_query.lock_for_reference", lambda db, title: None)

    r = _relink(client, headers, entry["id"], title_id=picked)

    assert r.status_code == 404, r.text
    assert _title_id(entry["id"]) != picked
