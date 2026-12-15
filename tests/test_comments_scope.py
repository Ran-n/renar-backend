#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 03:35:38.547590
Revised: 2026/12/14 04:46:11.494105

Which thread a comment belongs to, as POST /comments states it: a film or a book has no
season or episode, a show's episode thread names both its season and its episode, and a
season alone or an episode alone names no thread. Regression: any target stored a season
and an episode it had no use for, and a season without an episode was accepted.
"""

import pytest
from _book_helpers import book_title_id
from _catalog_helpers import catalog_title_id

pytestmark = pytest.mark.regression


def _post(client, headers, **fields):
    return client.post("/comments", json={"text": "A comment", **fields}, headers=headers)


def _title_of(kind: str) -> int:
    if kind == "book":
        return book_title_id()
    if kind == "film":
        return catalog_title_id("film", 949, "Heat")
    return catalog_title_id("tv_show", 70523, "Dark")


@pytest.mark.parametrize(
    ("kind", "fields"),
    [
        ("film", {"season": 1, "episode": 1}),
        ("film", {"season": 1}),
        ("film", {"episode": 1}),
        ("book", {"season": 1, "episode": 1}),
        ("book", {"episode": 1}),
    ],
)
def test_a_film_or_book_comment_has_no_season_or_episode(client, alice, kind, fields):
    _, headers = alice
    r = _post(client, headers, media_type=kind, title_id=_title_of(kind), **fields)
    assert (r.status_code, r.json()["detail"][0]["msg"]) == (
        422,
        "Value error, a film or book thread has no season or episode",
    )


@pytest.mark.parametrize("fields", [{"season": 1}, {"episode": 2}])
def test_a_season_and_an_episode_are_given_together(client, alice, fields):
    _, headers = alice
    r = _post(client, headers, media_type="tv_show", title_id=_title_of("show"), **fields)
    assert (r.status_code, r.json()["detail"][0]["msg"]) == (
        422,
        "Value error, season and episode must be given together",
    )


def test_a_show_comment_names_its_episode_or_the_whole_show(client, alice):
    _, headers = alice
    show = _title_of("show")
    assert _post(client, headers, media_type="tv_show", title_id=show, season=1, episode=2).status_code == 201
    assert _post(client, headers, media_type="tv_show", title_id=show).status_code == 201


def test_a_season_zero_episode_zero_is_a_real_thread(client, alice):
    """Season 0 and episode 0 (a pilot, a special) are valid numbers, so they count as given."""
    _, headers = alice
    r = _post(client, headers, media_type="tv_show", title_id=_title_of("show"), season=0, episode=0)
    assert r.status_code == 201, r.text


def _thread(client, headers, kind: str, **query):
    media_type = "tv_show" if kind == "show" else kind
    return client.get(
        "/comments", params={"title_id": _title_of(kind), "media_type": media_type, **query}, headers=headers
    )


@pytest.mark.parametrize("query", [{"season": 1}, {"episode": 2}])
def test_listing_a_season_without_an_episode_is_refused(client, alice, query):
    """GET /comments refuses the same half-named thread POST /comments does, instead of answering []."""
    _, headers = alice
    r = _thread(client, headers, "show", **query)
    assert r.status_code == 422, r.text
    assert r.json()["detail"] == "season and episode must be given together"


@pytest.mark.parametrize("kind", ["film", "book"])
def test_listing_a_film_or_book_thread_with_a_season_is_refused(client, alice, kind):
    _, headers = alice
    r = _thread(client, headers, kind, season=1, episode=1)
    assert r.status_code == 422, r.text
    assert r.json()["detail"] == "a film or book thread has no season or episode"


def test_listing_a_show_episode_thread_is_allowed(client, alice):
    _, headers = alice
    assert _thread(client, headers, "show", season=1, episode=2).status_code == 200
    assert _thread(client, headers, "show").status_code == 200


def test_listing_a_film_thread_without_a_season_is_allowed(client, alice):
    _, headers = alice
    assert _thread(client, headers, "film").status_code == 200


def test_listing_a_season_beyond_the_limit_is_refused(client, alice):
    """A season past MAX_SEASON_NUMBER is refused by the same bound POST /comments applies, not sent to the database."""
    _, headers = alice
    r = _thread(client, headers, "show", season=10**10, episode=1)
    assert r.status_code == 422, r.text
