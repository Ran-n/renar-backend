#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 03:19:03.800293
Revised: 2026/12/14 03:19:03.800293

The catalog's per-row paths run a fixed number of queries however many rows
they handle (catalog slice): an answer page's poster overrides, a book's stored
editions, and a TMDB refresh's entries (one count of specials, not one per
entry). Also the one caught-up rule that imports and refreshes share.
"""

from datetime import timedelta
from types import SimpleNamespace

import pytest
from _catalog_helpers import seed_title
from _query_count import recorded_queries

from renar_backend.catalog import progress
from renar_backend.catalog.editions import store_editions
from renar_backend.database import SessionLocal
from renar_backend.media.image_service import image_row_for
from renar_backend.models import LibraryEntry, MediaType, Title, User, WatchStatus, utcnow
from renar_backend.routers._catalog_answers import poster_overrides

pytestmark = pytest.mark.regression


def _premium(db, user_id: int) -> None:
    db.get(User, user_id).premium_until = utcnow() + timedelta(days=30)
    db.commit()


def _override_entries(db, user_id: int, numbers: range) -> None:
    for number in numbers:
        title_id = seed_title(db, MediaType.film, tmdb_id=number, title=f"Film {number}")
        image = image_row_for(f"poster {number}".encode(), db)
        db.add(LibraryEntry(user_id=user_id, title_id=title_id, custom_poster_image_id=image.id))
    db.commit()


def test_poster_overrides_cost_the_same_queries_however_many_entries(make_user):
    user, _ = make_user("ana")
    with SessionLocal() as db:
        _premium(db, user["id"])
        _override_entries(db, user["id"], range(1, 3))
    with SessionLocal() as db, recorded_queries() as few:
        overrides = poster_overrides(db, db.get(User, user["id"]), MediaType.film, keys={1, 2})
    assert set(overrides) == {1, 2}
    with SessionLocal() as db:
        _override_entries(db, user["id"], range(3, 7))
    with SessionLocal() as db, recorded_queries() as many:
        overrides = poster_overrides(db, db.get(User, user["id"]), MediaType.film, keys=set(range(1, 7)))
    assert len(overrides) == 6 and all(url.startswith("/images/") for url in overrides.values())
    assert len(few) == len(many)


def _edition(number: int, page_count: int = 100) -> dict:
    return {
        "openlibrary_edition_id": f"OL{number}M",
        "openlibrary_work_id": "OL1W",
        "isbn_13": None,
        "isbn_10": None,
        "page_count": page_count,
        "publisher": "Publisher",
        "publish_year": 2000 + number % 50,
        "language": "eng",
        "cover_id": None,
    }


def test_stored_editions_are_read_in_one_query_however_many():
    with SessionLocal() as db:
        title_id = seed_title(db, MediaType.book, openlibrary_work_id="OL1W", title="A book")
        store_editions(db, db.get(Title, title_id), [_edition(n) for n in range(40)])
        db.commit()
    with SessionLocal() as db:
        title = db.get(Title, title_id)
        with recorded_queries() as few:
            store_editions(db, title, [_edition(n) for n in range(4)])
        with recorded_queries() as many:
            rows = store_editions(db, title, [_edition(n) for n in range(40)])
    assert len(few) == len(many) == 1
    assert [row.openlibrary_edition_id for row in rows] == [f"OL{n}M" for n in range(40)]


def test_a_stored_edition_that_changed_is_updated():
    with SessionLocal() as db:
        title_id = seed_title(db, MediaType.book, openlibrary_work_id="OL1W", title="A book")
        store_editions(db, db.get(Title, title_id), [_edition(1)])
        db.commit()
    with SessionLocal() as db:
        rows = store_editions(db, db.get(Title, title_id), [_edition(1, page_count=321)])
        assert rows[0].page_count == 321
        db.commit()


def test_a_refresh_counts_specials_in_one_query_for_every_entry(make_user):
    users = [make_user(f"user{n}")[0] for n in range(3)]
    with SessionLocal() as db:
        show_id = seed_title(db, MediaType.tv_show, tmdb_id=1399, title="Show")
        show = db.get(Title, show_id)
        show.total_episodes = 3
        show.show_status = "Ended"
        for user in users:
            db.add(LibraryEntry(user_id=user["id"], title_id=show_id, status=WatchStatus.watching, episodes_watched=3))
        db.commit()
    with SessionLocal() as db:
        with recorded_queries() as statements:
            progress.refresh_title_entries(db, db.get(Title, show_id))
        db.commit()
        statuses = {entry.status for entry in db.query(LibraryEntry).filter(LibraryEntry.title_id == show_id)}
    watch_reads = [s for s in statements if "episode_watches" in s]
    assert len(watch_reads) == 1
    assert statuses == {WatchStatus.completed}


@pytest.mark.parametrize(
    ("show_status", "before", "after"),
    [
        ("Returning Series", WatchStatus.want_to_watch, WatchStatus.watching),
        ("Returning Series", WatchStatus.completed, WatchStatus.watching),
        ("Returning Series", WatchStatus.paused, WatchStatus.paused),
        ("Returning Series", WatchStatus.dropped, WatchStatus.dropped),
        ("Ended", WatchStatus.watching, WatchStatus.completed),
    ],
)
def test_one_caught_up_rule_for_imports_and_refreshes(show_status, before, after):
    item = SimpleNamespace(status=before, title_ref=Title(media_type=MediaType.tv_show, show_status=show_status))
    assert progress.caught_up_status(item) == after
