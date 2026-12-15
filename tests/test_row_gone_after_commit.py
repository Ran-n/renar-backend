#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/15 02:38:59.945357
Revised: 2026/12/15 08:40:07.457670

A row another request deletes between this request's read and its write, or
right after its commit, answers 404 and never a 500: a PATCH (whose watch
events take the entry's lock first), a rewatch, a season grade, a follow, a
list rename or item add, a poster clear. refresh_or_404 tells a deleted row
apart from any other failure, which it re-raises.
"""

from contextlib import contextmanager

import pytest
from _catalog_helpers import catalog_title_id
from _media_helpers import _create
from _race_helpers import fail_commit_adding, foreign_key_violation
from _season_helpers import _EpisodeRef, _rate, _SeasonRef, _watch, make_show
from sqlalchemy import event, select
from sqlalchemy.exc import InvalidRequestError
from sqlalchemy.orm import Session

from renar_backend.database import SessionLocal, engine
from renar_backend.models import Follow, LibraryEntry, List, ListItem, WatchEvent
from renar_backend.routers import media as media_router
from renar_backend.routers import seasons as seasons_router
from renar_backend.routers._row_refresh import refresh_or_404

pytestmark = pytest.mark.regression

GONE = (404, {"detail": "Not found"})


def _delete_after_commit(lookup):
    """An after_commit hook that deletes the row ``lookup`` finds, from another session, after the first commit."""
    fired = []

    def _hook(session):
        if fired or session.info.get("deleter"):
            return
        fired.append(True)
        with SessionLocal() as other:
            other.info["deleter"] = True
            other.delete(lookup(other))
            other.commit()

    return _hook


@contextmanager
def _listening(hook):
    event.listen(Session, "after_commit", hook)
    try:
        yield
    finally:
        event.remove(Session, "after_commit", hook)


def _deleted_after_it_was_read(monkeypatch, module, item_id: int) -> None:
    """Make the module's entry read return the entry and then delete it from another session: the race window
    between a request's read and the lock or write after it."""
    read = module._get_owned_item

    def _read_then_delete(entry_id, user, db):
        found = read(entry_id, user, db)
        with SessionLocal() as other:
            other.delete(other.get(LibraryEntry, item_id))
            other.commit()
        return found

    monkeypatch.setattr(module, "_get_owned_item", _read_then_delete)


def _sql_during(call) -> list[str]:
    statements: list[str] = []

    def _record(conn, cursor, statement, *args):
        statements.append(statement)

    event.listen(engine, "before_cursor_execute", _record)
    try:
        call()
    finally:
        event.remove(engine, "before_cursor_execute", _record)
    return statements


def _drop_watch_events(item_id: int) -> None:
    with SessionLocal() as db:
        db.query(WatchEvent).filter(WatchEvent.media_item_id == item_id).delete()
        db.commit()


# ---------- the entry lock: a PATCH and a rewatch take it before their reads and writes ----------


def test_a_patch_takes_the_entry_lock_before_its_watch_insert(client, alice):
    _, headers = alice
    film = _create(client, headers)
    statements = _sql_during(lambda: client.patch(f"/media/{film['id']}", json={"status": "watching"}, headers=headers))
    locks = [i for i, s in enumerate(statements) if "FROM media_items" in s and "FOR UPDATE" in s]
    inserts = [i for i, s in enumerate(statements) if s.startswith("INSERT INTO watch_events")]
    assert locks and inserts and locks[0] < inserts[0], statements


def test_a_rewatch_takes_the_entry_lock_before_its_reads(client, alice):
    _, headers = alice
    film = _create(client, headers, status="completed")
    statements = _sql_during(lambda: client.post(f"/media/{film['id']}/rewatch", json={}, headers=headers))
    locks = [i for i, s in enumerate(statements) if "FROM media_items" in s and "FOR UPDATE" in s]
    reads = [i for i, s in enumerate(statements) if "FROM watch_events" in s]
    assert locks and reads and locks[0] < reads[0], statements


# ---------- a row deleted meanwhile answers 404 ----------


def test_a_patch_of_an_entry_deleted_after_its_read_is_404_not_a_foreign_key_500(client, alice, monkeypatch):
    """The entry is already watching with no first watch, so the PATCH's only write is the watch insert: its
    foreign key to the deleted entry used to fail the request with a 500."""
    _, headers = alice
    film = _create(client, headers, status="watching")
    _drop_watch_events(film["id"])
    _deleted_after_it_was_read(monkeypatch, media_router, film["id"])
    r = client.patch(f"/media/{film['id']}", json={"status": "watching"}, headers=headers)
    assert (r.status_code, r.json()) == GONE


def test_a_patch_deleted_right_after_its_commit_is_404(client, alice):
    _, headers = alice
    film = _create(client, headers)
    hook = _delete_after_commit(lambda other: other.get(LibraryEntry, film["id"]))
    with _listening(hook):
        r = client.patch(f"/media/{film['id']}", json={"is_favorite": True}, headers=headers)
    assert (r.status_code, r.json()) == GONE


def test_a_rewatch_of_an_entry_deleted_after_its_read_is_404(client, alice, monkeypatch):
    _, headers = alice
    film = _create(client, headers, status="completed")
    _deleted_after_it_was_read(monkeypatch, media_router, film["id"])
    r = client.post(f"/media/{film['id']}/rewatch", json={}, headers=headers)
    assert (r.status_code, r.json()) == GONE


def test_a_season_grade_for_an_entry_deleted_after_its_read_is_404(client, alice, monkeypatch):
    item, headers = make_show(client, alice)
    _watch(client, headers, _EpisodeRef(item["id"], 1, 1))
    _watch(client, headers, _EpisodeRef(item["id"], 1, 2))
    _deleted_after_it_was_read(monkeypatch, seasons_router, item["id"])
    r = _rate(client, headers, _SeasonRef(item["id"], 1), rating=77)
    assert (r.status_code, r.json()) == GONE


def test_a_poster_clear_of_an_entry_deleted_right_after_its_commit_is_404(client, alice):
    _, headers = alice
    film = _create(client, headers)
    hook = _delete_after_commit(lambda other: other.get(LibraryEntry, film["id"]))
    with _listening(hook):
        r = client.delete(f"/media/{film['id']}/poster", headers=headers)
    assert (r.status_code, r.json()) == GONE


def test_following_a_user_deleted_meanwhile_is_404(client, alice, bob):
    _, headers = alice
    bob_user, _ = bob
    with fail_commit_adding(Follow, foreign_key_violation("follows_followed_id_fkey")):
        r = client.post(f"/users/{bob_user['id']}/follow", headers=headers)
    assert (r.status_code, r.json()) == (404, {"detail": "User not found"})


def test_a_list_deleted_right_after_its_rename_is_404(client, alice):
    _, headers = alice
    lst = client.post("/lists", json={"name": "Sci-fi"}, headers=headers).json()
    hook = _delete_after_commit(lambda other: other.get(List, lst["id"]))
    with _listening(hook):
        r = client.patch(f"/lists/{lst['id']}", json={"name": "Space"}, headers=headers)
    assert (r.status_code, r.json()) == GONE


def test_a_list_item_deleted_right_after_it_is_added_is_404(client, alice):
    _, headers = alice
    lst = client.post("/lists", json={"name": "Sci-fi"}, headers=headers).json()
    title_id = catalog_title_id("film", 949, "Heat")
    hook = _delete_after_commit(lambda other: other.scalar(select(ListItem).where(ListItem.list_id == lst["id"])))
    with _listening(hook):
        r = client.post(
            f"/lists/{lst['id']}/items",
            json={"media_type": "film", "title_id": title_id},
            headers=headers,
        )
    assert (r.status_code, r.json()) == GONE


def test_a_list_deleted_before_an_add_takes_its_lock_is_404(client, alice, monkeypatch):
    """Regression: the lock's read found no row and raised NoResultFound, a 500."""
    from renar_backend.routers import lists as lists_router

    _, headers = alice
    lst = client.post("/lists", json={"name": "Sci-fi"}, headers=headers).json()
    read = lists_router._get_owned_list_with_items

    def _read_then_delete(db, list_id, me):
        found = read(db, list_id, me)
        with SessionLocal() as other:
            other.delete(other.get(List, list_id))
            other.commit()
        return found

    monkeypatch.setattr(lists_router, "_get_owned_list_with_items", _read_then_delete)
    r = client.post(
        f"/lists/{lst['id']}/items",
        json={"media_type": "film", "title_id": catalog_title_id("film", 949, "Heat")},
        headers=headers,
    )
    assert (r.status_code, r.json()) == GONE


def test_deleting_a_list_takes_the_adds_lock_first(client, alice):
    """Regression: an add committed between the delete's read of the items and its delete
    of the list left an item behind, and the delete failed on its foreign key (a 500)."""
    _, headers = alice
    lst = client.post("/lists", json={"name": "Sci-fi"}, headers=headers).json()
    statements = _sql_during(lambda: client.delete(f"/lists/{lst['id']}", headers=headers))
    assert any("FROM lists" in s and "FOR UPDATE" in s for s in statements)


# ---------- refresh_or_404 ----------


def test_refresh_or_404_re_raises_an_error_that_is_not_a_deleted_row():
    """A row that was never stored has nothing to be deleted: its refresh error is not turned into a 404."""
    db = SessionLocal()
    try:
        with pytest.raises(InvalidRequestError):
            refresh_or_404(db, LibraryEntry(user_id=1, title_id=1))
    finally:
        db.close()
