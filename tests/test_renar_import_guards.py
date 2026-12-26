#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 02:51:10.747998
Revised: 2026/12/26 00:42:09.742007

The Renar-export import's guards: comment ids that
can't key a reply are dropped and counted, not a crash; dates are UTC and an
unreadable one is counted; the rewatch cap is per import; a library row with
neither a title nor a usable ref creates no title; an existing entry fills its
empty edition pages and counts episode-only changes as updated; a gone account
is refused cleanly; a logged status row is bounded; a title is refreshed from
TMDB once per run; a book comment lands on its book's title.
"""

import logging
from collections import Counter
from datetime import UTC, datetime

import pytest
from test_renar_import import _full_7z, _import_into, _library_7z
from test_renar_import_books import _entries, _row, library  # noqa: F401 the book fixture (Open Library fake)

from renar_backend.database import SessionLocal
from renar_backend.models import Comment, EpisodeWatch, MediaType, StreamingProvider, Title, WatchStatus
from renar_backend.tmdb import watch_providers
from renar_backend.users import renar_import, renar_import_comments, renar_import_library, renar_import_run
from renar_backend.users.renar_import_run import ImportRun
from renar_backend.users.renar_import_watches import WatchImport

pytestmark = pytest.mark.regression

_DARK = {"source": "series", "ref": "555", "title": "Dark", "status": "watching"}


def _run(rewatches: int, user_id: int = 0) -> ImportRun:
    return ImportRun(user_id=user_id, summary={}, report=lambda **fields: None, rewatches_left=rewatches)


def _comment(**fields) -> dict:
    return {"source": "series", "ref": "555", "title": "Dark", **fields}


def test_comment_ids_and_parents_that_are_not_numbers_or_text_are_dropped_and_counted(client, alice):
    _, headers = alice
    comments = [
        _comment(id=[1], text="list id", parent_id=None),
        _comment(id={"x": 1}, text="object id", parent_id=None),
        _comment(id=True, text="bool id", parent_id=None),
        _comment(id=2, text="the root", parent_id=None),
        {"id": 3, "text": "reply to a list", "parent_id": [2]},
        {"id": 4, "text": "reply to an object", "parent_id": {"x": 1}},
        {"id": 5, "text": "reply to a bool", "parent_id": True},
    ]
    summary = _import_into(client, _full_7z(comments=comments), headers)
    assert summary["comments"] == 1
    assert summary["comments_skipped"] == 6


def test_a_comment_root_with_a_text_id_keeps_its_replies(client, alice):
    _, headers = alice
    comments = [_comment(id="a-1", text="root", parent_id=None), {"id": "a-2", "text": "reply", "parent_id": "a-1"}]
    summary = _import_into(client, _full_7z(comments=comments), headers)
    assert (summary["comments"], summary["comments_skipped"]) == (2, 0)


def test_a_comment_date_without_a_zone_is_utc_and_an_unusable_one_is_counted():
    job = renar_import_comments._CommentImport(SessionLocal(), _run(0))
    try:
        assert job._created({"created_at": "2020-01-01T10:00:00"}) == datetime(2020, 1, 1, 10, tzinfo=UTC)
        assert job._created({"created_at": "2020-01-01T10:00:00"}).tzinfo is UTC
        before = datetime.now(UTC)
        for unusable in ("not a date", "2999-01-01T00:00:00+00:00"):
            assert before <= job._created({"created_at": unusable}) <= datetime.now(UTC)
        assert job.dropped == {"comments with an unreadable or future date, kept with the import time": 2}
    finally:
        job.db.close()


def test_an_episode_watch_date_without_a_zone_is_utc_and_an_unreadable_one_is_counted():
    dropped: Counter[str] = Counter()
    rows = [
        {"season": 1, "episode": 1, "watched_at": "2020-01-01T20:00:00"},
        {"season": 1, "episode": 2, "watched_at": "not a date"},
    ]
    before = datetime.now(UTC)
    with SessionLocal() as db:
        assert WatchImport(db, _run(0), dropped).episodes(2_000_000_001, rows) == 2
        added = sorted((w for w in db.new if isinstance(w, EpisodeWatch)), key=lambda w: w.episode)
        db.rollback()
    assert added[0].watched_at == datetime(2020, 1, 1, 20, tzinfo=UTC)
    assert before <= added[1].watched_at <= datetime.now(UTC)
    assert added[1].watched_at.tzinfo is UTC
    assert dropped == {"episode watches with an unreadable date, kept with the import time": 1}


def test_the_rewatch_cap_is_per_import_and_every_dropped_rewatch_is_counted(client, alice):
    _, headers = alice
    first = _film_id(client, headers, "First")
    second = _film_id(client, headers, "Second")
    rows = [{"watched_at": f"2020-01-0{day}T10:00:00Z"} for day in (1, 2, 3, 4)]
    dropped: Counter[str] = Counter()
    run = _run(2)
    with SessionLocal() as db:
        watches = WatchImport(db, run, dropped)
        assert watches.events(first, rows) == 2
        assert watches.events(second, rows) == 0
        db.rollback()
    assert run.rewatches_left == 0
    assert dropped == {"watch events over the import limit": 6}


def _film_id(client, headers, title: str) -> int:
    r = client.post("/media", json={"media_type": "film", "title": title}, headers=headers)
    assert r.status_code == 201, r.text
    return r.json()["id"]


def test_a_library_row_with_no_title_and_no_usable_ref_creates_no_title(client, alice):
    _, headers = alice
    rows = [
        {"source": "series", "title": "", "ref": None, "status": "watching"},
        {"source": "films", "title": "  ", "ref": "not-a-number", "status": "watching"},
    ]
    summary = _import_into(client, _library_7z(rows), headers)
    assert (summary["library_entries"], summary["library_skipped"]) == (0, 2)
    with SessionLocal() as db:
        assert db.query(Title).filter(Title.title == "").count() == 0


def test_a_streaming_service_is_stored_under_the_catalog_name_not_the_files(client, alice, monkeypatch):
    """Regression: the file's provider_name became the shared row's name for every account."""
    _, headers = alice
    monkeypatch.setattr(watch_providers, "all_providers", lambda: [watch_providers.Provider(8, "Netflix", None, 1)])
    name = "P" * 101
    row = {
        "source": "series",
        "ref": "555",
        "title": "Dark",
        "status": "watching",
        "episode_watches": [{"season": 1, "episode": 1, "screen": "tv", "provider_id": 8, "provider_name": name}],
    }
    summary = _import_into(client, _library_7z([row]), headers)
    assert summary["episodes"] == 1
    with SessionLocal() as db:
        assert db.get(StreamingProvider, 8).name == "Netflix"


def test_an_existing_book_fills_its_empty_edition_pages(client, alice, library):  # noqa: F811 the fixture
    _, headers = alice
    _import_into(client, _library_7z([_row(edition_pages=None)]), headers)
    summary = _import_into(client, _library_7z([_row(edition_pages=400)]), headers)
    assert (summary["library_updated"], summary["library_entries"]) == (1, 0)
    [entry] = _entries(alice[0]["id"])
    assert entry.edition_pages == 400


def test_an_existing_entry_that_only_gains_episodes_is_counted_updated(client, alice):
    _, headers = alice
    _import_into(client, _library_7z([_DARK]), headers)
    gained = {**_DARK, "episode_watches": [{"season": 1, "episode": 1}]}
    summary = _import_into(client, _library_7z([gained]), headers)
    assert (summary["library_updated"], summary["library_skipped"], summary["episodes"]) == (1, 0, 1)


def test_an_existing_entry_with_nothing_new_is_counted_skipped(client, alice):
    _, headers = alice
    _import_into(client, _library_7z([_DARK]), headers)
    summary = _import_into(client, _library_7z([_DARK]), headers)
    assert (summary["library_updated"], summary["library_skipped"]) == (0, 1)


def test_an_import_whose_account_is_gone_is_refused_with_a_clear_message(caplog):
    user_id = 2_000_000_123
    try:
        with caplog.at_level(logging.WARNING):
            renar_import.run(user_id, _library_7z([_DARK]))
        progress = renar_import.progress(user_id)
    finally:
        renar_import._progress.pop(user_id, None)
    assert progress["error"] == "This account no longer exists."
    assert f"refused for user_id={user_id}" in caplog.text


def test_an_unknown_status_row_is_logged_in_a_bounded_form(caplog):
    row = {"status_history": [{"status": "nope", "padding": "z" * 5000}]}
    with caplog.at_level(logging.INFO):
        history = renar_import_library._status_history_rows(row, WatchStatus.watching)
    assert history == [(WatchStatus.watching, None)]
    assert "unknown status skipped" in caplog.text
    assert "z" * 201 not in caplog.text


def test_a_title_is_refreshed_from_tmdb_once_per_run_not_once_per_comment(client, alice, monkeypatch):
    _, headers = alice
    refreshed: list[int] = []
    monkeypatch.setattr(renar_import_run, "refresh_title_details", lambda db, title: refreshed.append(title.id))
    comments = [_comment(id=1, text="first", parent_id=None), _comment(id=2, text="second", parent_id=None)]
    summary = _import_into(client, _full_7z(comments=comments), headers)
    assert summary["comments"] == 2
    assert len(refreshed) == 1


def test_a_book_comment_root_lands_on_its_books_title(client, alice, library):  # noqa: F811 the fixture
    _, headers = alice
    comments = [
        {"id": 1, "source": "books", "ref": "OL66554W", "title": "Pride and Prejudice", "text": "a classic"},
    ]
    summary = _import_into(client, _full_7z(comments=comments), headers)
    assert summary["comments"] == 1
    with SessionLocal() as db:
        comment = db.query(Comment).filter(Comment.user_id == alice[0]["id"]).one()
        title = db.get(Title, comment.title_id)
        assert title.media_type == MediaType.book
        assert title.openlibrary_work_id == "OL66554W"
