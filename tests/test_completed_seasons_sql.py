#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 04:45:21.761332
Revised: 2026/12/14 04:45:21.761332

What completed_seasons (catalog/progress.py) returns, whichever way it reads
the rows: a season is complete when every aired episode of it has a watch;
an unaired or undated episode doesn't hold it back; a watch the catalog
doesn't list doesn't count against it; a season with no aired episode is
never complete.
"""

from datetime import date

import pytest
from _catalog_helpers import seed_title

from renar_backend.catalog.progress import completed_seasons
from renar_backend.database import SessionLocal
from renar_backend.models import Episode, EpisodeWatch, LibraryEntry, MediaType

pytestmark = pytest.mark.regression

AIRED = date(2000, 1, 1)
NOT_YET = date(2999, 1, 1)


def _show(
    db, user_id: int, *, episodes: list[tuple[int, int, date | None]], watched: list[tuple[int, int]]
) -> LibraryEntry:
    title_id = seed_title(db, MediaType.tv_show, tmdb_id=9001, title="Catalog show")
    for season, number, air_date in episodes:
        db.add(Episode(title_id=title_id, season=season, episode_number=number, air_date=air_date))
    entry = LibraryEntry(user_id=user_id, title_id=title_id)
    db.add(entry)
    db.flush()
    for season, number in watched:
        db.add(EpisodeWatch(media_item_id=entry.id, season=season, episode=number))
    db.commit()
    return entry


def test_completed_seasons_follow_the_rules(make_user):
    user, _ = make_user("ana")
    episodes = [
        (1, 1, AIRED),
        (1, 2, AIRED),
        (1, 3, AIRED),  # season 1: all aired, all watched
        (2, 1, AIRED),
        (2, 2, AIRED),  # season 2: one aired episode left unwatched
        (3, 1, AIRED),
        (3, 2, NOT_YET),
        (3, 3, None),  # season 3: the rest has not aired
        (4, 1, NOT_YET),
        (4, 2, None),  # season 4: nothing aired yet
        (5, 1, AIRED),  # season 5: aired, unwatched; the watch below names another episode
    ]
    watched = [(1, 1), (1, 2), (1, 3), (2, 1), (3, 1), (5, 9)]
    with SessionLocal() as db:
        entry = _show(db, user["id"], episodes=episodes, watched=watched)
        entry_id = entry.id
    with SessionLocal() as db:
        item = db.get(LibraryEntry, entry_id)
        assert completed_seasons(db, item) == [1, 3]
        assert completed_seasons(db, item, 3) == [3]
        assert completed_seasons(db, item, 2) == []
        assert completed_seasons(db, item, 4) == []
        assert completed_seasons(db, item, 5) == []
