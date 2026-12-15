#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/15 01:11:19.579826
Revised: 2026/12/15 02:39:00.004965

A TMDB refresh that changes a show's status keeps a user's own completion of
an ended show that has nothing counted yet, and still reopens an airing show to watching, never want_to_watch.
Unmarking the last episode of a completed show is covered in test_episodes.py.
"""

from _catalog_helpers import seed_title

from renar_backend.catalog import progress
from renar_backend.database import SessionLocal
from renar_backend.models import LibraryEntry, MediaType, Title, WatchStatus


def _seed(make_user, show_status: str, status: WatchStatus) -> tuple[int, int]:
    """A three-episode show in `show_status` and one viewer's entry on it with no
    watches counted. Returns (title id, entry id)."""
    user = make_user("viewer")[0]
    with SessionLocal() as db:
        title_id = seed_title(db, MediaType.tv_show, tmdb_id=880101, title="Refreshed")
        show = db.get(Title, title_id)
        show.total_episodes = 3
        show.show_status = show_status
        entry = LibraryEntry(user_id=user["id"], title_id=title_id, status=status, episodes_watched=0)
        db.add(entry)
        db.commit()
        return title_id, entry.id


def _refresh_then_status(title_id: int, entry_id: int) -> WatchStatus:
    with SessionLocal() as db:
        progress.refresh_title_entries(db, db.get(Title, title_id))
        db.commit()
    with SessionLocal() as db:
        return db.get(LibraryEntry, entry_id).status


def test_a_refresh_keeps_a_user_completed_ended_show_with_nothing_counted(make_user):
    title_id, entry_id = _seed(make_user, "Ended", WatchStatus.completed)
    assert _refresh_then_status(title_id, entry_id) == WatchStatus.completed


def test_a_refresh_reopens_an_airing_show_completed_with_nothing_counted_to_watching(make_user):
    title_id, entry_id = _seed(make_user, "Returning Series", WatchStatus.completed)
    assert _refresh_then_status(title_id, entry_id) == WatchStatus.watching
