#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 19:48:31.667445
Revised: 2026/12/10 19:55:06.966701

Community ratings of every episode of one show, in one answer.
"""

from _catalog_helpers import catalog_title_id
from _episode_helpers import _show

# ---------- community episode ratings, whole show ----------


def _show_ratings(client, headers, title_id: int | None = None):
    asked = catalog_title_id("tv_show", 70523) if title_id is None else title_id
    return client.get("/media/episode-ratings/show", params={"title_id": asked}, headers=headers)


def test_show_episode_ratings_lists_every_rated_episode_in_order(client, alice, bob):
    """One call returns the average and count of each rated episode,
    ordered by season then episode; unrated episodes are absent."""
    _, a = alice
    _, b = bob
    a_show = _show(client, a, title_id=catalog_title_id("tv_show", 70523, "Dark"))
    b_show = _show(client, b, title_id=catalog_title_id("tv_show", 70523, "Dark"))
    client.put(f"/media/{a_show['id']}/episodes/2/1", json={"watched": True, "rating": 90}, headers=a)
    client.put(f"/media/{a_show['id']}/episodes/1/2", json={"watched": True, "rating": 80}, headers=a)
    client.put(f"/media/{b_show['id']}/episodes/1/2", json={"watched": True, "rating": 60}, headers=b)
    client.put(f"/media/{a_show['id']}/episodes/1/1", json={"watched": True}, headers=a)  # watched, unrated

    r = _show_ratings(client, a)
    assert r.status_code == 200, r.text
    assert r.json() == [
        {"season": 1, "episode": 2, "average": 70, "count": 2},
        {"season": 2, "episode": 1, "average": 90, "count": 1},
    ]


def test_show_episode_ratings_agree_with_the_single_episode_endpoint(client, alice, bob):
    _, a = alice
    _, b = bob
    a_show = _show(client, a, title_id=catalog_title_id("tv_show", 70523, "Dark"))
    b_show = _show(client, b, title_id=catalog_title_id("tv_show", 70523, "Dark"))
    client.put(f"/media/{a_show['id']}/episodes/1/1", json={"watched": True, "rating": 81}, headers=a)
    client.put(f"/media/{b_show['id']}/episodes/1/1", json={"watched": True, "rating": 60}, headers=b)
    single = client.get(
        "/media/episode-ratings",
        params={"title_id": catalog_title_id("tv_show", 70523), "season": 1, "episode": 1},
        headers=a,
    ).json()
    (row,) = _show_ratings(client, a).json()
    assert {"average": row["average"], "count": row["count"]} == single


def test_show_episode_ratings_drop_an_episode_whose_last_rating_is_cleared(client, alice):
    _, headers = alice
    show = _show(client, headers, title_id=catalog_title_id("tv_show", 70523, "Dark"))
    client.put(f"/media/{show['id']}/episodes/1/1", json={"watched": True, "rating": 80}, headers=headers)
    client.put(f"/media/{show['id']}/episodes/1/1", json={"watched": True}, headers=headers)
    assert _show_ratings(client, headers).json() == []


def test_show_episode_ratings_only_cover_the_asked_show(client, alice):
    _, headers = alice
    dark = _show(client, headers, title_id=catalog_title_id("tv_show", 70523, "Dark"))
    other = _show(client, headers, title_id=catalog_title_id("tv_show", 1399, "Other"), title="Other")
    client.put(f"/media/{dark['id']}/episodes/1/1", json={"watched": True, "rating": 80}, headers=headers)
    client.put(f"/media/{other['id']}/episodes/1/1", json={"watched": True, "rating": 20}, headers=headers)
    assert _show_ratings(client, headers).json() == [{"season": 1, "episode": 1, "average": 80, "count": 1}]


def test_show_episode_ratings_unknown_show_is_not_found(client, alice):
    _, headers = alice
    r = _show_ratings(client, headers, 2_000_000_000)
    assert r.status_code == 404
    assert r.json()["detail"] == "Not found"


def test_show_episode_ratings_validation_and_auth(client, alice):
    _, headers = alice
    assert (
        client.get("/media/episode-ratings/show", params={"title_id": catalog_title_id("tv_show", 70523)}).status_code
        == 401
    )
    assert _show_ratings(client, headers, 0).status_code == 422
    assert client.get("/media/episode-ratings/show", headers=headers).status_code == 422
