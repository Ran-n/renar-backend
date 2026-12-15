#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 19:55:03.421002
Revised: 2026/12/14 04:46:11.868357

Season ratings: rating a completed season, editing and clearing it.
Concurrent writes are in test_season_ratings_races.py.
"""

import pytest
from _season_helpers import _EpisodeRef, _episodes, _rate, _SeasonRef, _unwatch, _watch, make_show

from renar_backend.database import SessionLocal
from renar_backend.models import SeasonRating

pytestmark = pytest.mark.regression


@pytest.fixture
def show(client, alice):
    return make_show(client, alice)


# ---------- rating ----------


def test_rate_a_completed_season_and_read_it_back(client, show):
    item, headers = show
    _watch(client, headers, _EpisodeRef(item["id"], 1, 1))
    _watch(client, headers, _EpisodeRef(item["id"], 1, 2), rating=30)  # the finale's grade must not leak in
    assert _episodes(client, headers, item["id"])["season_ratings"] == []
    r = _rate(client, headers, _SeasonRef(item["id"], 1), rating=88)
    assert r.status_code == 200, r.text
    assert r.json() == {"season": 1, "rating": 88}
    assert _episodes(client, headers, item["id"])["season_ratings"] == [{"season": 1, "rating": 88}]


def test_rerating_updates_the_one_row(client, show):
    item, headers = show
    _watch(client, headers, _EpisodeRef(item["id"], 1, 1))
    _watch(client, headers, _EpisodeRef(item["id"], 1, 2))
    _rate(client, headers, _SeasonRef(item["id"], 1), rating=88)
    assert _rate(client, headers, _SeasonRef(item["id"], 1), rating=60).json() == {"season": 1, "rating": 60}
    db = SessionLocal()
    try:
        assert db.query(SeasonRating).count() == 1
    finally:
        db.close()


def test_rating_an_unfinished_season_is_refused(client, show):
    item, headers = show
    _watch(client, headers, _EpisodeRef(item["id"], 1, 1))
    r = _rate(client, headers, _SeasonRef(item["id"], 1), rating=88)
    assert r.status_code == 409
    assert "every aired episode" in r.json()["detail"]
    assert _episodes(client, headers, item["id"])["season_ratings"] == []


@pytest.mark.parametrize("rating", [0, 101, -5, "high", None])
def test_out_of_range_rating_rejected(client, show, rating):
    item, headers = show
    _watch(client, headers, _EpisodeRef(item["id"], 1, 1))
    _watch(client, headers, _EpisodeRef(item["id"], 1, 2))
    assert _rate(client, headers, _SeasonRef(item["id"], 1), rating=rating).status_code == 422


def test_rating_bounds_accepted(client, show):
    item, headers = show
    _watch(client, headers, _EpisodeRef(item["id"], 1, 1))
    _watch(client, headers, _EpisodeRef(item["id"], 1, 2))
    assert _rate(client, headers, _SeasonRef(item["id"], 1), rating=1).status_code == 200
    assert _rate(client, headers, _SeasonRef(item["id"], 1), rating=100).status_code == 200


def test_season_ratings_are_per_season(client, show):
    item, headers = show
    for season, episode in ((1, 1), (1, 2), (2, 1)):
        _watch(client, headers, _EpisodeRef(item["id"], season, episode))
    _rate(client, headers, _SeasonRef(item["id"], 2), rating=70)
    _rate(client, headers, _SeasonRef(item["id"], 1), rating=90)
    assert _episodes(client, headers, item["id"])["season_ratings"] == [
        {"season": 1, "rating": 90},
        {"season": 2, "rating": 70},
    ]


def test_film_has_no_seasons(client, alice):
    _, headers = alice
    film = client.post("/media", json={"media_type": "film", "title": "Heat"}, headers=headers).json()
    assert _rate(client, headers, _SeasonRef(film["id"], 1), rating=80).status_code == 422


def test_other_users_show_not_found(client, show, bob):
    item, _ = show
    _, b = bob
    assert _rate(client, b, _SeasonRef(item["id"], 1), rating=80).status_code == 404
    assert client.delete(f"/media/{item['id']}/seasons/1/rating", headers=b).status_code == 404


def test_season_rating_needs_auth(client, show):
    item, _ = show
    assert client.put(f"/media/{item['id']}/seasons/1/rating", json={"rating": 80}).status_code == 401
    assert client.delete(f"/media/{item['id']}/seasons/1/rating").status_code == 401


def test_negative_season_rejected(client, show):
    item, headers = show
    assert _rate(client, headers, _SeasonRef(item["id"], -1), rating=80).status_code == 422


def test_clear_rating(client, show):
    item, headers = show
    _watch(client, headers, _EpisodeRef(item["id"], 1, 1))
    _watch(client, headers, _EpisodeRef(item["id"], 1, 2))
    _rate(client, headers, _SeasonRef(item["id"], 1), rating=88)
    assert client.delete(f"/media/{item['id']}/seasons/1/rating", headers=headers).status_code == 204
    assert _episodes(client, headers, item["id"])["season_ratings"] == []
    # nothing left to remove: still fine
    assert client.delete(f"/media/{item['id']}/seasons/1/rating", headers=headers).status_code == 204


def test_rating_survives_unwatching_but_season_is_no_longer_rateable(client, show):
    """Unwatching an episode keeps the grade (a mistaken unmark must not
    destroy it) but takes the season off the rateable list and refuses a
    new grade until it is finished again."""
    item, headers = show
    _watch(client, headers, _EpisodeRef(item["id"], 1, 1))
    _watch(client, headers, _EpisodeRef(item["id"], 1, 2))
    _rate(client, headers, _SeasonRef(item["id"], 1), rating=88)
    _unwatch(client, headers, _EpisodeRef(item["id"], 1, 2))
    body = _episodes(client, headers, item["id"])
    assert body["season_ratings"] == [{"season": 1, "rating": 88}]
    assert body["completed_seasons"] == []
    assert _rate(client, headers, _SeasonRef(item["id"], 1), rating=50).status_code == 409
    # clearing is still allowed
    assert client.delete(f"/media/{item['id']}/seasons/1/rating", headers=headers).status_code == 204


def test_set_and_clear_publish_library_changed(client, show, monkeypatch):
    from renar_backend.routers import seasons

    item, headers = show
    _watch(client, headers, _EpisodeRef(item["id"], 1, 1))
    _watch(client, headers, _EpisodeRef(item["id"], 1, 2))
    events = []
    monkeypatch.setattr(seasons, "publish_event", lambda user_id, name: events.append(name))
    _rate(client, headers, _SeasonRef(item["id"], 1), rating=88)
    client.delete(f"/media/{item['id']}/seasons/1/rating", headers=headers)
    client.delete(f"/media/{item['id']}/seasons/1/rating", headers=headers)  # no-op: no event
    assert events == ["library_changed", "library_changed"]
