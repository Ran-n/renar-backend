#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 03:35:38.893098
Revised: 2026/12/14 03:35:38.893098

Query counts that must not grow with the number of rows: editing a review (its likes and
each liker, read for the reaction counts) and the new-episode checker (whether each tracker
watched the episode or was told about it: two queries for all trackers, not two each).
Regression: both ran a query per like or per tracker.
"""

from datetime import timedelta

import pytest
from _catalog_helpers import catalog_title_id
from _query_count import recorded_queries
from _race_helpers import commit_elsewhere

from renar_backend.database import SessionLocal
from renar_backend.models import ReviewWhitelist, utc_today
from renar_backend.social.notifier import check_new_episodes

pytestmark = pytest.mark.regression

AIRED_YESTERDAY = (utc_today() - timedelta(days=1)).isoformat()


def _fake_fetch(tmdb_id: int) -> dict:
    """TMDB's show answer: an episode that aired yesterday."""
    return {
        "name": "Dark",
        "last_episode_to_air": {
            "air_date": AIRED_YESTERDAY,
            "season_number": 2,
            "episode_number": 3,
            "name": "Ghosts",
        },
    }


def _statements_of_a_patch(client, headers, review_id: int, *, text: str) -> int:
    with recorded_queries() as statements:
        r = client.patch(f"/media/reviews/{review_id}", json={"text": text, "rating": 70}, headers=headers)
    assert r.status_code == 200, r.text
    return len(statements)


def test_editing_a_review_takes_the_same_queries_however_many_likes_it_has(client, alice, make_user):
    user, headers = alice
    commit_elsewhere(ReviewWhitelist(user_id=user["id"]))
    r = client.post(
        "/media/reviews",
        params={"title_id": catalog_title_id("film", 949, "Heat"), "media_type": "film"},
        json={"text": "Good", "rating": 80},
        headers=headers,
    )
    assert r.status_code == 201, r.text
    review_id = r.json()["id"]

    def like_from(name: str) -> None:
        _, liker_headers = make_user(name)
        assert client.post(f"/media/reviews/{review_id}/like", headers=liker_headers).status_code == 204

    for name in ("bob", "carol"):
        like_from(name)
    with_two = _statements_of_a_patch(client, headers, review_id, text="Edited once")
    for name in ("dave", "erin", "frank"):
        like_from(name)
    with_five = _statements_of_a_patch(client, headers, review_id, text="Edited again")

    assert with_five == with_two


def _track(client, headers) -> None:
    r = client.post(
        "/media",
        json={"media_type": "tv_show", "title_id": catalog_title_id("tv_show", 70523, "Dark"), "status": "watching"},
        headers=headers,
    )
    assert r.status_code == 201, r.text


def _lookups(statements: list[str]) -> int:
    """The statements that read the watches or the notices of the episode."""
    return sum(1 for s in statements if "from episode_watches" in s.lower() or "from notifications" in s.lower())


def _run_checker(statements: list) -> int:
    with recorded_queries() as seen, SessionLocal() as db:
        created = check_new_episodes(db, fetch=_fake_fetch)
    statements.extend(seen)
    return created


def test_the_checker_looks_up_the_watches_and_notices_in_fixed_queries(client, alice, make_user):
    _, headers = alice
    _track(client, headers)
    _, bob_headers = make_user("bob")
    _track(client, bob_headers)
    with_two: list = []
    assert _run_checker(with_two) == 2

    for name in ("carol", "dave", "erin"):
        _, other = make_user(name)
        _track(client, other)
    with_five: list = []
    assert _run_checker(with_five) == 3  # the three new trackers are told; the first two already were

    assert _lookups(with_five) == _lookups(with_two)
