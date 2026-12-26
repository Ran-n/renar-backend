#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/15 02:40:49.416025
Revised: 2026/12/26 03:30:40.876884

Regression tests for how a TV Time row lands on a title: a list's series takes
over a TVDB-only title its TMDB match names, and a TVDB-keyed entry dropped for one
on the TMDB title its row leads to returns the user's surviving entry, never the dead id
(users/tvtime_import.py).
"""

import pytest
from test_tvtime_defects import _count

import renar_backend.users.tvtime_import as imports_mod
from renar_backend.catalog.titles import title_key_of
from renar_backend.database import SessionLocal
from renar_backend.models import LibraryEntry, MediaType, Title, WatchStatus

pytestmark = pytest.mark.regression


def test_a_list_series_takes_over_a_tvdb_only_title_its_tmdb_match_names(client, alice, monkeypatch):
    db = SessionLocal()
    try:
        db.add(Title(media_type=MediaType.tv_show, title="Old Name", tvdb_id=200))  # an earlier TVDB-fallback import
        db.commit()
    finally:
        db.close()
    monkeypatch.setattr(imports_mod, "_find_tv_by_tvdb", lambda tvdb_id: {"id": 501, "name": "Some Show"})
    db = SessionLocal()
    try:
        title_id = imports_mod._resolve_list_series("200", db)
        db.commit()
    finally:
        db.close()
    assert _count(Title, tvdb_id=200) == 1
    assert _count(Title, id=title_id, tmdb_id=501, tvdb_id=200) == 1


def _show_entry_request(user_id: int, *, tmdb_id: int, tvdb_id: int, existing_map: dict) -> imports_mod._EntryRequest:
    """A show row with both ids, as _process_show builds it, against a given start-of-run snapshot."""
    return imports_mod._EntryRequest(
        user_id=user_id,
        media_type=MediaType.tv_show,
        tmdb_id=tmdb_id,
        title="Show",
        title_meta={},
        entry_fields={"status": WatchStatus.watching},
        title_key=("tv_show", title_key_of("Show")),
        tmdb_key=("tv_show", tmdb_id),
        existing_map=existing_map,
        reconcile=lambda entry, fields: False,
        tvdb_id=tvdb_id,
        tvdb_key=("tv_show_tvdb", tvdb_id),
    )


def _seed_winner_and_loser(user_id: int) -> tuple[int, int]:
    """The TMDB-keyed winner and the TVDB-only loser, each tracked by the user. Returns their entry ids."""
    with SessionLocal() as db:
        winner = Title(media_type=MediaType.tv_show, title="Show", tmdb_id=777)
        loser = Title(media_type=MediaType.tv_show, title="Show", tvdb_id=5555)
        db.add_all([winner, loser])
        db.flush()
        winner_entry = LibraryEntry(user_id=user_id, title_id=winner.id, status=WatchStatus.watching)
        loser_entry = LibraryEntry(user_id=user_id, title_id=loser.id, status=WatchStatus.watching)
        db.add_all([winner_entry, loser_entry])
        db.commit()
        return winner_entry.id, loser_entry.id


def test_a_tvdb_entry_dropped_for_one_on_the_tmdb_title_returns_the_users_surviving_entry(client, alice):
    user_id = alice[0]["id"]
    winner_entry_id, loser_entry_id = _seed_winner_and_loser(user_id)
    # The snapshot knew only the TVDB-keyed entry; the user also tracks the TMDB winner (a sibling row's doing).
    request = _show_entry_request(
        user_id, tmdb_id=777, tvdb_id=5555, existing_map={("tv_show_tvdb", 5555): loser_entry_id}
    )
    item_id, _is_new, _changed, error, _dup = imports_mod._upsert_library_entry(request)
    assert error is False
    assert item_id == winner_entry_id  # never the dead loser id
    assert _count(LibraryEntry, id=loser_entry_id) == 0
    assert _count(LibraryEntry, id=winner_entry_id) == 1
