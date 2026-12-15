#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 07:22:59.665276
Revised: 2026/12/14 04:46:11.658300

The books' edge paths (items 72-76) the feature tests don't reach: a
concurrent author insert, Open Library calls that refuse or find nothing,
an explicit null ISBN, the background loops' disabled and failing runs,
and the media-type matches' guard for a type
nobody handles (a bug in a caller's query, not a user's input).
"""

import asyncio
import types
from datetime import date

import pytest
from _watch_minutes import item_watch_minutes

from renar_backend import books_periodic, task_runs
from renar_backend.catalog import authors
from renar_backend.catalog.authors import AuthorSpec, find_or_create_author
from renar_backend.database import SessionLocal
from renar_backend.models import Author, MediaType
from renar_backend.openlibrary import openlibrary_api
from renar_backend.openlibrary.openlibrary_http import OpenLibraryNotFound
from renar_backend.routers import stats, upcoming
from renar_backend.social import notifier

pytestmark = pytest.mark.regression

_PODCAST = "podcast"  # no such media type: what a wrong query would hand over


# ---------- authors ----------


def test_an_author_takes_open_librarys_newer_name():
    with SessionLocal() as db:
        first = find_or_create_author(db, AuthorSpec("J. Austen", "OL21594A"))
        db.commit()
        again = find_or_create_author(db, AuthorSpec("Jane Austen", "OL21594A"))
        assert again.id == first.id and again.name == "Jane Austen"


def test_an_author_a_concurrent_request_created_is_found(monkeypatch):
    with SessionLocal() as db:
        existing = find_or_create_author(db, AuthorSpec("Jane Austen", "OL21594A"))
        db.commit()
        real = authors._lookup
        misses = [None]  # the first look misses: the row came in after it

        def _lookup(db, spec):
            return misses.pop() if misses else real(db, spec)

        monkeypatch.setattr(authors, "_lookup", _lookup)
        assert find_or_create_author(db, AuthorSpec("Jane Austen", "OL21594A")).id == existing.id


def test_an_author_insert_that_fails_for_another_reason_raises(monkeypatch):
    with SessionLocal() as db:
        find_or_create_author(db, AuthorSpec("Jane Austen", "OL21594A"))
        db.commit()
        monkeypatch.setattr(authors, "_lookup", lambda db, spec: None)
        with pytest.raises(Exception, match="uq_|unique|duplicate"):
            find_or_create_author(db, AuthorSpec("Someone", "OL21594A"))


def test_one_author_named_twice_is_linked_once():
    assert [s.name for s in authors._cleaned([AuthorSpec("Ann"), AuthorSpec(" Ann "), AuthorSpec("")])] == ["Ann"]
    with SessionLocal() as db:
        assert db.query(Author).count() == 0


# ---------- Open Library ----------


def test_open_library_calls_refuse_unknown_choices():
    with pytest.raises(ValueError):
        openlibrary_api.trending("hourly")
    with pytest.raises(ValueError):
        openlibrary_api.cover(1, "XL")


@pytest.mark.parametrize("location", ["/works/OL66554W", "/authors/OL1A", None])
def test_a_redirect_to_itself_or_nowhere_is_not_found(fake_openlibrary, location):
    fake_openlibrary.json["/works/OL66554W.json"] = {"type": {"key": "/type/redirect"}, "location": location}
    with pytest.raises(OpenLibraryNotFound):
        openlibrary_api.work("OL66554W")


def test_an_explicit_null_isbn(client, alice, fake_openlibrary):
    body = {"media_type": "book", "title": "Notes", "isbn": None}
    entry = client.post("/media", json=body, headers=alice[1])
    assert entry.status_code == 201, entry.text
    r = client.patch(f"/media/{entry.json()['id']}", json={"isbn": None}, headers=alice[1])
    assert r.status_code == 422


# ---------- the books' background loops ----------


class _Stop(Exception):
    pass


def _run_loop_once(monkeypatch, *, enabled: bool, work) -> list[tuple]:
    recorded: list[tuple] = []
    sleeps = iter([None])

    async def _sleep(seconds):
        if next(sleeps, _Stop) is _Stop:
            raise _Stop

    monkeypatch.setattr(books_periodic.asyncio, "sleep", _sleep)
    monkeypatch.setattr(task_runs, "is_enabled", lambda key: enabled)
    monkeypatch.setattr(task_runs, "get_interval_minutes", lambda key: 1)
    monkeypatch.setattr(
        task_runs, "record_run", lambda key, started, outcome, detail: recorded.append((outcome, detail))
    )
    with pytest.raises(_Stop):
        asyncio.run(books_periodic._task_loop("book_edition_guess", work, "editions guessed"))
    return recorded


def test_a_disabled_book_task_records_nothing(monkeypatch, caplog):
    assert _run_loop_once(monkeypatch, enabled=False, work=lambda db: 1) == []
    assert "skipped: disabled" in caplog.text


def test_a_book_task_run_is_recorded_ok_or_failed(monkeypatch):
    assert _run_loop_once(monkeypatch, enabled=True, work=lambda db: 3) == [("ok", "3 editions guessed")]

    def _broken(db):
        raise RuntimeError("bug")

    assert _run_loop_once(monkeypatch, enabled=True, work=_broken) == [("error", "run failed, see server logs")]


# ---------- the media-type guards ----------


def _entry(media_type):
    return types.SimpleNamespace(
        media_type=media_type, is_favorite=False, rating=None, genres=[], pages_read=10, status=None
    )


def test_every_media_type_match_refuses_an_unknown_type():
    with pytest.raises(ValueError):
        stats._tally_library([_entry(_PODCAST)], stats._LibraryExtras({}, {}))
    with pytest.raises(ValueError):
        item_watch_minutes(_entry(_PODCAST))
    with pytest.raises(ValueError):
        upcoming._upcoming_entry(_entry(_PODCAST), _entry(_PODCAST), date(2026, 12, 10))
    with pytest.raises(ValueError):
        notifier.tmdb_fetch_for(_PODCAST, show=print, film=print)


def test_a_book_has_no_watch_minutes():
    assert item_watch_minutes(_entry(MediaType.book)) == 0
