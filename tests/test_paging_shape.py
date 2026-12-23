#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/23 12:59:10.007907
Revised: 2026/12/23 12:59:10.007907

Every list endpoint pages the same way (routers/_paging.py): `limit` 1 to 500 (60 when
omitted) and `offset`, with the page's size in X-Page-Size. The pages of GET /upcoming,
which used to answer the whole library at once, are walked here; the other lists have
their own page walks beside their other tests.
"""

from datetime import timedelta

import pytest
from _catalog_helpers import catalog_title_id

from renar_backend.database import SessionLocal
from renar_backend.models import LibraryEntry, MediaType, Title, WatchStatus, utc_today

pytestmark = pytest.mark.regression

_PATHS = [
    "/comments?media_type=film&title_id={title}",
    "/feed",
    "/lists",
    "/media",
    "/notifications",
    "/upcoming",
    "/users/blocked",
    "/users/{user}/followers",
    "/users/{user}/following",
    "/users/{user}/media",
]


@pytest.fixture
def path_of(alice):
    ids = {"user": alice[0]["id"], "title": catalog_title_id("film", 949, "Heat")}
    return lambda path: path.format(**ids)


@pytest.mark.parametrize("path", _PATHS)
def test_every_list_takes_limit_and_offset(client, alice, path_of, path):
    url, headers = path_of(path), alice[1]
    omitted = client.get(url, headers=headers)
    assert (omitted.status_code, omitted.headers["X-Page-Size"]) == (200, "60")
    asked = client.get(url, params={"limit": 7, "offset": 3} | _query(url), headers=headers)
    assert (asked.status_code, asked.json(), asked.headers["X-Page-Size"]) == (200, [], "7")
    for wrong in ({"limit": 0}, {"limit": 501}, {"offset": -1}):
        assert client.get(url, params=wrong | _query(url), headers=headers).status_code == 422, wrong


def _query(url: str) -> dict[str, str]:
    """The url's own query, which httpx would replace with ``params``."""
    return dict(part.split("=") for part in url.partition("?")[2].split("&") if part)


def _library(user_id: int) -> list[int]:
    """Seven titles still to come (two of them today, three on one day) and four that never show; the
    ids of the seven, soonest first and by title id within a day."""
    today = utc_today()
    film, show = MediaType.film, MediaType.tv_show
    want, dropped = WatchStatus.want_to_watch, WatchStatus.dropped
    rows = [
        (film, 3, want), (show, 1, WatchStatus.watching), (film, 1, want), (show, 1, WatchStatus.paused),
        (film, 0, want), (show, 0, WatchStatus.watching), (show, 9, WatchStatus.completed),
        (film, -1, want), (show, None, WatchStatus.watching), (show, 2, dropped), (film, 2, WatchStatus.completed),
    ]  # fmt: skip
    with SessionLocal() as db:
        coming = []
        for number, (kind, days, status) in enumerate(rows, 1):
            day = None if days is None else today + timedelta(days=days)
            when = {"release_date": day} if kind == film else {"next_episode_air_date": day, "next_episode_season": 1}
            title = Title(media_type=kind, tmdb_id=number, title=f"T{number}", **when)
            db.add(title)
            db.flush()
            db.add(LibraryEntry(user_id=user_id, title_id=title.id, status=status))
            if number <= 7:
                coming.append((day, title.id))
        db.commit()
    return [title_id for _, title_id in sorted(coming)]


@pytest.mark.parametrize("size", [1, 2, 3, 60])
def test_walking_upcoming_gives_every_title_once_soonest_first(client, alice, size):
    expected = _library(alice[0]["id"])
    seen = []
    while page := client.get("/upcoming", params={"limit": size, "offset": len(seen)}, headers=alice[1]).json():
        assert len(page) <= size
        seen += [entry["title_id"] for entry in page]
    assert seen == expected


def test_the_filters_of_upcoming_count_before_the_page_is_cut(client, alice):
    _library(alice[0]["id"])
    params = {"media_type": "tv_show", "status_filter": "watching", "limit": 1, "offset": 1}
    (entry,) = client.get("/upcoming", params=params, headers=alice[1]).json()
    assert (entry["media_type"], entry["days_until"]) == ("tv_show", 1)
