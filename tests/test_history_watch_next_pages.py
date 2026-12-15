#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 03:35:38.826364
Revised: 2026/12/14 03:35:38.826364

Two pages ranked in SQL instead of in Python over the whole list: the films of
GET /upcoming/history (the newest `limit` by release date plus the films sharing the last
one's day, rank() as the TV history does) and Home's Watch Next order
(GET /media?order_by=last_watched, row_number() over the whole list, then the page). Both
used to load every row of the user's list for one page.
"""

from datetime import timedelta

import pytest
from _catalog_helpers import catalog_title_id
from _query_count import recorded_queries
from _upcoming_helpers import _add, _set_title_for_entry

from renar_backend.models import utc_today

pytestmark = pytest.mark.regression


def _film(client, headers, film: tuple[int, str, str]) -> dict:
    """A film of the library, named by its (TMDB id, title, status)."""
    tmdb_id, title, status = film
    return _add(
        client,
        headers,
        media_type="film",
        title=title,
        title_id=catalog_title_id("film", tmdb_id, title),
        status=status,
    )


def _released_film(client, headers, film: tuple[int, str, str], *, released) -> dict:
    item = _film(client, headers, film)
    _set_title_for_entry(client, headers, item["id"], release_date=released)
    return item


def _uses(statements: list[str], window: str) -> bool:
    """Whether one of the statements ranks rows with this window function."""
    return any(window in s.lower() for s in statements)


def test_the_history_page_holds_the_newest_films_and_the_whole_last_day(client, alice):
    _, headers = alice
    today = utc_today()
    newest = _released_film(client, headers, (101, "Newest", "completed"), released=today - timedelta(days=1))
    tied_a = _released_film(client, headers, (102, "Tied A", "completed"), released=today - timedelta(days=5))
    tied_b = _released_film(client, headers, (103, "Tied B", "completed"), released=today - timedelta(days=5))
    _released_film(client, headers, (104, "Oldest", "completed"), released=today - timedelta(days=30))

    r = client.get("/upcoming/history", params={"media_type": "film", "limit": 2}, headers=headers)

    assert r.status_code == 200, r.text
    ids = [item["item_id"] for item in r.json()]
    assert ids[0] == newest["id"]
    assert set(ids[1:]) == {tied_a["id"], tied_b["id"]}  # the two share a day: their order is not fixed


def test_the_history_ranks_the_films_in_sql(client, alice):
    """Regression: every released film of the user was loaded for each history page."""
    _, headers = alice
    _released_film(client, headers, (105, "Dated", "completed"), released=utc_today() - timedelta(days=2))
    with recorded_queries() as statements:
        r = client.get("/upcoming/history", params={"media_type": "film", "limit": 1}, headers=headers)
    assert r.status_code == 200, r.text
    assert _uses(statements, "rank() over")


def test_watch_next_pages_follow_one_order_across_pages(client, alice):
    _, headers = alice
    films = [_film(client, headers, (200 + n, f"Reading {n}", "watching")) for n in range(4)]
    newest_first = [item["id"] for item in reversed(films)]

    pages: list[int] = []
    for offset in (0, 2):
        r = client.get(
            "/media",
            params={"status_filter": "watching", "order_by": "last_watched", "limit": 2, "offset": offset},
            headers=headers,
        )
        assert r.status_code == 200, r.text
        pages += [item["id"] for item in r.json()]

    assert pages == newest_first


def test_watch_next_ranks_the_list_in_sql(client, alice):
    """Regression: the whole in-progress list was loaded into Python for each page."""
    _, headers = alice
    _film(client, headers, (210, "Reading", "watching"))
    with recorded_queries() as statements:
        r = client.get(
            "/media",
            params={"status_filter": "watching", "order_by": "last_watched", "limit": 1},
            headers=headers,
        )
    assert r.status_code == 200, r.text
    assert _uses(statements, "row_number() over")
