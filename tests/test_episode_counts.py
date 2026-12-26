#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/26 18:39:44.720965
Revised: 2026/12/26 18:39:44.720965

The episode counts an entry is answered with: how many regular episodes have
aired and how many of those are left, in the library, a followed account's
library, the feed and GET /media/keys. An episode that hasn't aired is never
one left to watch, a special never stands in for a regular one, and a title
without a known episode catalog has no counts at all.
"""

from datetime import date, timedelta

import pytest
from _query_count import recorded_queries

from renar_backend.catalog.progress import apply_status, episodes_left
from renar_backend.database import SessionLocal
from renar_backend.models import (
    Edition,
    Episode,
    EpisodeWatch,
    Follow,
    LibraryEntry,
    MediaType,
    Title,
    WatchStatus,
    utc_today,
)

pytestmark = pytest.mark.regression

AIRED = date(2000, 1, 1)
NOT_YET = date(2999, 1, 1)
AIRING = {(1, 1): AIRED, (1, 2): AIRED, (2, 1): AIRED, (2, 2): NOT_YET, (2, 3): None, (3, 1): NOT_YET}


def _seed(
    user_id: int,
    *,
    kind: MediaType = MediaType.tv_show,
    episodes: dict[tuple[int, int], date | None] | None = None,
    **entry,
) -> int:
    """An entry of ``user_id`` on a title of its own with this episode catalog; the entry's id."""
    watched = entry.pop("watched", [])
    with SessionLocal() as db:
        title = Title(media_type=kind, title="Counted", total_episodes=len(episodes or {}) or None)
        db.add(title)
        db.flush()
        for (season, number), air_date in (episodes or {}).items():
            db.add(Episode(title_id=title.id, season=season, episode_number=number, air_date=air_date))
        entry.setdefault("episodes_watched", len(watched))
        row = LibraryEntry(user_id=user_id, title_id=title.id, **entry)
        db.add(row)
        db.flush()
        for season, number in watched:
            db.add(EpisodeWatch(media_item_id=row.id, season=season, episode=number))
        db.commit()
        return row.id


def _counts(row: dict) -> tuple[int | None, int | None]:
    return row["episodes_aired"], row["episodes_left"]


CASES = {
    "an airing show with announced episodes": ({"episodes": AIRING, "watched": [(1, 1)]}, (3, 2)),
    "up to date with an airing show": ({"episodes": AIRING, "watched": [(1, 1), (1, 2), (2, 1)]}, (3, 0)),
    "specials watched": (
        {"episodes": {**AIRING, (0, 1): AIRED, (0, 2): AIRED}, "watched": [(0, 1), (0, 2), (1, 1)]},
        (3, 2),
    ),
    "counted by hand without episode rows": ({"episodes": AIRING, "episodes_watched": 2}, (3, 1)),
    "counted by hand past what aired": ({"episodes": AIRING, "episodes_watched": 9}, (3, 0)),
    "counted by hand below the specials": (
        {"episodes": {**AIRING, (0, 1): AIRED}, "watched": [(0, 1)], "episodes_watched": 0},
        (3, 3),
    ),
    "a completed show": (
        {"episodes": {(1, 1): AIRED, (1, 2): AIRED}, "status": WatchStatus.completed},
        (2, 0),
    ),
    "nothing aired yet": ({"episodes": {(1, 1): NOT_YET, (1, 2): None}}, (0, 0)),
    "only specials known": ({"episodes": {(0, 1): AIRED}, "watched": [(0, 1)]}, (None, None)),
    "an unknown catalog": ({"episodes_watched": 4}, (None, None)),
    "a completed show with an unknown catalog": ({"status": WatchStatus.completed}, (None, None)),
    "a film": ({"kind": MediaType.film, "status": WatchStatus.completed}, (None, None)),
    "a book": ({"kind": MediaType.book, "pages_read": 5}, (None, None)),
}


@pytest.mark.parametrize(("seed", "expected"), CASES.values(), ids=CASES.keys())
def test_every_answer_has_the_same_counts(client, alice, bob, seed, expected):
    user, headers = alice
    reader, reader_headers = bob
    item_id = _seed(user["id"], **seed)
    with SessionLocal() as db:
        db.add(Follow(follower_id=reader["id"], followed_id=user["id"]))
        db.commit()
    listed = client.get("/media", headers=headers).json()
    assert [_counts(row) for row in listed] == [expected]
    home = client.get("/media?order_by=last_watched", headers=headers).json()
    assert [_counts(row) for row in home if row["id"] == item_id] == [expected] * len(home)
    assert _counts(client.get(f"/media/{item_id}", headers=headers).json()) == expected
    assert [_counts(row) for row in client.get("/media/keys", headers=headers).json()] == [expected]
    others = client.get(f"/users/{user['id']}/media", headers=reader_headers).json()
    assert [_counts(row) for row in others] == [expected]
    assert [_counts(row) for row in client.get("/feed", headers=reader_headers).json()] == [expected]


def test_an_episode_counts_from_the_day_it_airs(client, alice):
    user, headers = alice
    today = utc_today()
    item_id = _seed(user["id"], episodes={(1, 1): today, (1, 2): today + timedelta(days=1)})
    assert _counts(client.get(f"/media/{item_id}", headers=headers).json()) == (1, 1)


def test_the_answer_to_a_change_has_the_counts_after_it(client, alice):
    user, headers = alice
    item_id = _seed(user["id"], episodes=AIRING, status=WatchStatus.watching)
    changed = client.patch(f"/media/{item_id}", json={"episodes_watched": 2}, headers=headers).json()
    assert _counts(changed) == (3, 1)
    assert changed["total_episodes"] == len(AIRING)  # still every announced one


@pytest.mark.parametrize(
    ("at", "current_total", "next_total"),
    [
        ((1, 1), 2, 2),
        ((1, 2), 2, 1),  # next is S2E1: one of its three has aired
        ((2, 1), 1, 2),  # next is S2E2, which hasn't aired: counted up to it
        ((2, 2), 2, 3),  # watched before its date: counted up to it
        ((2, 3), 3, 1),  # next is S3E1, of a season with nothing aired
        ((3, 1), 1, None),
        ((9, 1), None, 2),  # a season the catalog doesn't know
        ((None, None), None, 2),
    ],
)
def test_a_season_counts_what_aired_up_to_the_episode_named(client, alice, at, current_total, next_total):
    user, headers = alice
    season, episode = at
    item_id = _seed(user["id"], episodes=AIRING, current_season=season, current_episode=episode)
    item = client.get(f"/media/{item_id}", headers=headers).json()
    assert (item["current_season_total_episodes"], item["next_season_total_episodes"]) == (current_total, next_total)


def test_a_season_numbered_through_the_show_counts_episodes_not_numbers(client, alice):
    user, headers = alice
    episodes = {(2, 11): AIRED, (2, 12): AIRED, (2, 13): NOT_YET}
    item_id = _seed(user["id"], episodes=episodes, current_season=2, current_episode=11)
    item = client.get(f"/media/{item_id}", headers=headers).json()
    assert (item["current_season_total_episodes"], item["next_season_total_episodes"]) == (2, 2)


def test_keys_carry_the_entry_and_its_pages(client, alice):
    user, headers = alice
    show = _seed(user["id"], episodes=AIRING, status=WatchStatus.paused)
    film = _seed(user["id"], kind=MediaType.film)
    books = {
        name: _seed(user["id"], kind=MediaType.book, status=WatchStatus.watching, pages_read=12, edition_pages=own)
        for name, own in (("own", 300), ("edition", None), ("title", None), ("unknown", None))
    }
    with SessionLocal() as db:
        for name in ("own", "edition", "title"):
            db.get(LibraryEntry, books[name]).title_ref.page_count = 100
        for name in ("own", "edition"):
            entry = db.get(LibraryEntry, books[name])
            entry.edition = Edition(title_id=entry.title_id, openlibrary_edition_id=f"OL{entry.id}M", page_count=200)
        db.commit()
    keys = {row["entry_id"]: row for row in client.get("/media/keys", headers=headers).json()}
    assert {row["status"] for row in keys.values()} == {"paused", "want_to_watch", "watching"}
    assert keys[show]["status"] == "paused"
    pages = {entry_id: (row["pages_read"], row["pages_total"]) for entry_id, row in keys.items()}
    assert pages == {
        show: (None, None),
        film: (None, None),
        books["own"]: (12, 300),
        books["edition"]: (12, 200),
        books["title"]: (12, 100),
        books["unknown"]: (12, None),
    }
    listed = {row["id"]: row["pages_total"] for row in client.get("/media", headers=headers).json()}
    assert listed == {entry_id: total for entry_id, (_, total) in pages.items()}


@pytest.mark.parametrize("path", ["/media", "/media/keys", "/feed", "/users/{alice}/media"])
def test_the_counts_take_the_same_queries_however_many_entries(client, alice, bob, path):
    user, headers = alice
    with SessionLocal() as db:
        db.add(Follow(follower_id=bob[0]["id"], followed_id=user["id"]))
        db.commit()
    asked_by = headers if path.startswith("/media") else bob[1]
    path = path.format(alice=user["id"])
    taken = []
    for more in (2, 6):
        for _ in range(more):
            _seed(user["id"], episodes=AIRING, watched=[(0, 1), (1, 1)])
        with recorded_queries() as statements:
            rows = client.get(path, headers=asked_by).json()
        taken.append((len(rows), len(statements)))
    assert [rows for rows, _ in taken] == [2, 8]
    assert taken[0][1] == taken[1][1]


def test_an_entry_of_no_session_has_no_counts():
    entry = LibraryEntry(status=WatchStatus.watching)
    assert (entry.episodes_aired, entry.episodes_left) == (None, None)


@pytest.mark.parametrize(("watched", "specials"), [(0, 0), (2, 0), (3, 1), (3, 0), (4, 1), (5, 1)])
def test_nothing_is_left_exactly_when_the_status_rule_says_caught_up(watched, specials):
    entry = LibraryEntry(
        status=WatchStatus.watching, episodes_watched=watched, title_ref=Title(media_type=MediaType.tv_show)
    )
    left = episodes_left(entry.status, 3, watched - specials)
    apply_status(entry, 3, specials)
    assert (left == 0) == (entry.status == WatchStatus.completed)
