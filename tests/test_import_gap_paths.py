#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/15 12:11:34.169404
Revised: 2026/12/15 12:12:39.625595

The importers' rarely taken paths: a row whose entry is merged away or deleted
while the import runs, a constraint that is not the race the code expects, a
film already tracked by name that TV Time doesn't report as watched, and a
list deleted in the app during the import.
"""

from collections import Counter
from types import SimpleNamespace

import pytest
from _gdpr_zip import build_gdpr_zip
from _race_helpers import unique_violation
from sqlalchemy.exc import IntegrityError
from test_tvtime_import_gaps import _patch_tmdb, _run

import renar_backend.users.tvtime_import as tvtime
from renar_backend.database import SessionLocal
from renar_backend.models import LibraryEntry, MediaType, WatchStatus
from renar_backend.users import renar_import_books, renar_import_library, renar_import_social


def _request(user_id: int, title: str, **fields) -> tvtime._EntryRequest:
    return tvtime._EntryRequest(
        user_id=user_id,
        media_type=MediaType.film,
        tmdb_id=None,
        title=title,
        title_meta={},
        entry_fields={"status": WatchStatus.completed},
        title_key=("film", title.casefold()),
        tmdb_key=None,
        existing_map={},
        reconcile=lambda entry, fields: False,
        **fields,
    )


def _film_entry(client, headers, title: str) -> int:
    r = client.post("/media", json={"media_type": "film", "title": title, "status": "want_to_watch"}, headers=headers)
    assert r.status_code == 201, r.text
    return r.json()["id"]


def test_a_book_entry_with_its_own_page_count_unset_and_none_in_the_file_is_unchanged():
    entry = SimpleNamespace(title_ref=SimpleNamespace(media_type=MediaType.book), pages_read=5, edition_pages=None)
    assert renar_import_books.reconcile_book(entry, {"pages_read": 3}, Counter()) is False
    assert entry.edition_pages is None


def test_a_library_row_that_is_not_an_object_has_no_kind():
    assert renar_import_library._row_kind("not a row") is None


def test_a_follow_refused_by_a_constraint_other_than_a_gone_account_is_raised(client, alice, bob, monkeypatch):
    def refused(*args, **kwargs):
        raise unique_violation("ck_some_other_rule")

    monkeypatch.setattr(renar_import_social, "_add_follow", refused)
    with SessionLocal() as db, pytest.raises(IntegrityError):
        renar_import_social._follow_one(db, alice[0]["id"], bob[0]["id"])


def test_an_entry_merged_away_with_none_surviving_leaves_its_row_out(client, alice, monkeypatch):
    item_id = _film_entry(client, alice[1], "Merged Away")

    def merge_away(db, req, title_row):
        db.delete(db.get(LibraryEntry, item_id))
        db.flush()

    monkeypatch.setattr(tvtime, "_backfill", merge_away)
    monkeypatch.setattr(tvtime, "_surviving_entry", lambda db, req: None)
    with SessionLocal() as db:
        assert tvtime._reconcile_existing(db, _request(alice[0]["id"], "Merged Away"), item_id) == tvtime._FAILED
    with SessionLocal() as db:
        assert db.get(LibraryEntry, item_id) is not None  # rolled back: only the row is left out


def test_an_insert_refused_by_a_constraint_that_is_no_title_race_is_raised(client, alice, monkeypatch):
    def refused(*args, **kwargs):
        raise unique_violation("ck_some_other_rule")

    monkeypatch.setattr(tvtime, "date_latest_status", refused)
    with SessionLocal() as db, pytest.raises(IntegrityError):
        tvtime._insert_entry(db, _request(alice[0]["id"], "Never Stored"))


def test_no_surviving_entry_when_the_title_is_gone_too(client, alice):
    with SessionLocal() as db:
        assert tvtime._surviving_entry(db, _request(alice[0]["id"], "No Such Film Anywhere")) is None


def test_syncing_progress_skips_an_entry_deleted_since_its_watches_were_read():
    class _Db:
        committed = False

        def query(self, *args):
            return self

        def filter(self, *args):
            return self

        def all(self):
            return ["a watch"]

        def get(self, *args, **kwargs):
            return None  # deleted meanwhile

        def commit(self):
            self.committed = True

    owner = SimpleNamespace(db=_Db())
    tvtime._Import._sync_progress_for(owner, [1])
    assert owner.db.committed


def test_a_film_tracked_by_name_and_not_watched_is_skipped_without_a_search(client, alice, monkeypatch):
    _film_entry(client, alice[1], "Obscure Film")
    _patch_tmdb(monkeypatch)

    def no_search(name, year):
        raise AssertionError("a film tracked by name and not watched needs no search")

    monkeypatch.setattr(tvtime, "_search_movie", no_search)
    events = [{"movie_name": "Obscure Film", "type": "follow", "created_at": "2024-01-01 10:00:00"}]
    summary = _run(alice[0]["id"], build_gdpr_zip(movie_events=events))
    assert summary["skipped"] >= 1


def test_a_list_deleted_in_the_app_during_the_import_counts_an_error(monkeypatch):
    monkeypatch.setattr(tvtime, "lock_list_for_add", lambda db, lst: False)
    owner = SimpleNamespace(
        db=None,
        summary=Counter(),
        user_id=1,
        _get_or_create_list=lambda name: SimpleNamespace(id=5),
        _resolve_list_titles=lambda row, caches: [],
    )
    tvtime._Import._import_list_row(owner, {"name": "Gone list"}, caches=None)
    assert owner.summary["errors"] == 1
