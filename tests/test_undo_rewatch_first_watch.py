#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 04:41:30.406851
Revised: 2026/12/14 18:25:15.260736

DELETE /media/{id}/rewatch removes only a rewatch. A scope watched once and
never rewatched has nothing to undo: 404, and its first watch, its rating and
its watched row stay. Regression: the undo deleted the first watch event (and
the rating on it).
"""

import pytest
from _episode_helpers import _watched
from _season_helpers import _EpisodeRef, _watch, make_show

pytestmark = pytest.mark.regression


def _undo(client, headers, item_id: int, *, body: dict):
    return client.request("DELETE", f"/media/{item_id}/rewatch", json=body, headers=headers)


def _events(client, headers, item_id: int, *, body: dict) -> list[dict]:
    params = {k: v for k, v in body.items() if v is not None}
    return client.get(f"/media/{item_id}/rewatch-events", params=params, headers=headers).json()


def test_undo_of_an_episode_watched_once_is_404_and_keeps_the_first_watch(client, alice):
    item, headers = make_show(client, alice)
    ref = _EpisodeRef(item["id"], 1, 1)
    _watch(client, headers, ref, rating=70)
    r = _undo(client, headers, item["id"], body={"season": 1, "episode": 1})
    assert (r.status_code, r.json()["detail"]) == (404, "No rewatch to undo")
    assert (1, 1) in _watched(client, headers, item["id"])
    events = _events(client, headers, item["id"], body={"season": 1, "episode": 1})
    assert [(e["is_initial"], e["rating"]) for e in events] == [(True, 70)]


def test_undo_of_a_film_watched_once_is_404_and_keeps_its_rating(client, alice):
    _, headers = alice
    r = client.post(
        "/media",
        json={"media_type": "film", "title": "Heat", "status": "completed", "rating": 80},
        headers=headers,
    )
    assert r.status_code == 201, r.text
    item_id = r.json()["id"]
    r = _undo(client, headers, item_id, body={})
    assert (r.status_code, r.json()["detail"]) == (404, "No rewatch to undo")
    assert client.get(f"/media/{item_id}", headers=headers).json()["rating"] == 80
    assert [e["is_initial"] for e in _events(client, headers, item_id, body={})] == [True]


def test_undo_removes_the_rewatch_and_keeps_the_first_watch(client, alice):
    item, headers = make_show(client, alice)
    ref = _EpisodeRef(item["id"], 1, 1)
    _watch(client, headers, ref, rating=70)
    assert (
        client.post(f"/media/{item['id']}/rewatch", json={"season": 1, "episode": 1}, headers=headers).status_code
        == 200
    )
    assert _undo(client, headers, item["id"], body={"season": 1, "episode": 1}).status_code == 200
    events = _events(client, headers, item["id"], body={"season": 1, "episode": 1})
    assert [e["is_initial"] for e in events] == [True]
    assert (1, 1) in _watched(client, headers, item["id"])
