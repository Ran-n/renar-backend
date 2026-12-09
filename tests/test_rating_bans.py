#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/09 12:00:00.000000
Revised: 2026/12/09 12:00:00.000000

Banned accounts leave ratings out of every average and count (film ratings,
episode ratings, the show's episode list): the rating triggers skip a banned
owner, a ban or unban moves that user's contributions in the same transaction,
and deleting a user never removes a contribution twice.
"""

import pytest
from conftest import hard_delete

from renar_backend.database import SessionLocal
from renar_backend.models import User

FILM = {"media_type": "film", "tmdb_id": 949, "title": "Heat"}
SHOW = {"tmdb_id": 70523, "season": 1, "episode": 1}


@pytest.fixture
def carol(make_user):
    return make_user("carol")


def _set_banned(user_id: int, banned: bool) -> None:
    with SessionLocal() as db:
        db.get(User, user_id).banned = banned
        db.commit()


def _film_rating(client, headers) -> dict:
    return client.get("/media/ratings", params={"media_type": "film", "tmdb_id": 949}, headers=headers).json()


def _episode_rating(client, headers) -> dict:
    return client.get("/media/episode-ratings", params=SHOW, headers=headers).json()


def _rate_film(client, headers, rating: int) -> None:
    r = client.post("/media", json={**FILM, "rating": rating}, headers=headers)
    assert r.status_code == 201, r.text


def _rate_episode(client, headers, rating: int) -> None:
    show = client.post(
        "/media",
        json={"media_type": "tv_show", "tmdb_id": 70523, "title": "Dark", "total_episodes": 3},
        headers=headers,
    )
    assert show.status_code == 201, show.text
    r = client.put(
        f"/media/{show.json()['id']}/episodes/1/1",
        json={"watched": True, "rating": rating},
        headers=headers,
    )
    assert r.status_code in (200, 204), r.text


def test_a_banned_raters_film_rating_leaves_the_average_until_unbanned(client, alice, bob):
    alice_user, alice_headers = alice
    bob_user, bob_headers = bob
    _rate_film(client, alice_headers, 80)
    _rate_film(client, bob_headers, 60)
    assert _film_rating(client, alice_headers) == {"average": 70, "count": 2}

    _set_banned(bob_user["id"], True)
    assert _film_rating(client, alice_headers) == {"average": 80, "count": 1}

    _set_banned(bob_user["id"], False)
    assert _film_rating(client, alice_headers) == {"average": 70, "count": 2}


def test_a_banned_raters_episode_rating_leaves_the_average_until_unbanned(client, alice, bob):
    alice_user, alice_headers = alice
    bob_user, bob_headers = bob
    _rate_episode(client, alice_headers, 80)
    _rate_episode(client, bob_headers, 60)
    assert _episode_rating(client, alice_headers) == {"average": 70, "count": 2}

    _set_banned(bob_user["id"], True)
    assert _episode_rating(client, alice_headers) == {"average": 80, "count": 1}

    _set_banned(bob_user["id"], False)
    assert _episode_rating(client, alice_headers) == {"average": 70, "count": 2}


def test_deleting_a_rater_removes_its_rating_once_whether_or_not_it_was_banned(client, alice, bob, carol):
    """A rater removed while counted leaves the totals once; a rater removed while
    banned had already left them, so nothing is taken off twice."""
    _, alice_headers = alice
    bob_user, bob_headers = bob
    carol_user, carol_headers = carol
    _rate_film(client, alice_headers, 80)
    _rate_film(client, bob_headers, 60)
    _rate_film(client, carol_headers, 40)
    hard_delete(bob_user["id"])
    assert _film_rating(client, alice_headers) == {"average": 60, "count": 2}

    _set_banned(carol_user["id"], True)
    hard_delete(carol_user["id"])
    assert _film_rating(client, alice_headers) == {"average": 80, "count": 1}
