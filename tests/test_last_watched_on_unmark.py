#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 04:43:33.167201
Revised: 2026/12/14 18:47:03.441913

An episode unmark leaves the entry's last_watched_at at the newest watch that
remains. With no watch left at all it is cleared, not kept at the date of the
watch that was removed. Home, Watch Next and the diary handle the cleared stamp.
Regression: unmarking every episode kept the removed watch's date.
"""

from datetime import UTC, datetime

import pytest
from _season_helpers import _EpisodeRef, _unwatch, _watch, make_show

from renar_backend.database import SessionLocal
from renar_backend.models import LibraryEntry

pytestmark = pytest.mark.regression


def _stamp(client, headers, item_id: int):
    return client.get(f"/media/{item_id}", headers=headers).json()["last_watched_at"]


def test_unmarking_the_only_watch_clears_last_watched_at(client, alice):
    item, headers = make_show(client, alice)
    _watch(client, headers, _EpisodeRef(item["id"], 1, 1))
    assert _stamp(client, headers, item["id"]) is not None
    _unwatch(client, headers, _EpisodeRef(item["id"], 1, 1))
    assert _stamp(client, headers, item["id"]) is None


def test_unmarking_one_of_two_keeps_the_stamp_at_the_remaining_watch(client, alice):
    item, headers = make_show(client, alice)
    _watch(client, headers, _EpisodeRef(item["id"], 1, 1))
    _watch(client, headers, _EpisodeRef(item["id"], 1, 2))
    _unwatch(client, headers, _EpisodeRef(item["id"], 1, 2))
    assert _stamp(client, headers, item["id"]) is not None


def test_the_cleared_stamp_is_handled_by_the_lists(client, alice):
    item, headers = make_show(client, alice)
    _watch(client, headers, _EpisodeRef(item["id"], 1, 1))
    _unwatch(client, headers, _EpisodeRef(item["id"], 1, 1))
    assert client.get("/media", headers=headers).status_code == 200
    assert client.get("/diary", headers=headers).status_code == 200
    assert client.get("/upcoming", headers=headers).status_code == 200


def _set_stamp(item_id: int, when) -> None:
    with SessionLocal() as db:
        db.get(LibraryEntry, item_id).last_watched_at = when
        db.commit()


def _completed_film(client, headers) -> dict:
    film = client.post("/media", json={"media_type": "film", "title": "Heat"}, headers=headers).json()
    client.patch(f"/media/{film['id']}", json={"status": "completed"}, headers=headers)
    return film


def test_removing_a_films_only_watch_clears_its_stamp(client, alice):
    _, headers = alice
    film = _completed_film(client, headers)
    assert _stamp(client, headers, film["id"]) is not None
    (only,) = client.get(f"/media/{film['id']}/rewatch-events", headers=headers).json()
    r = client.delete(f"/media/{film['id']}/rewatch-events/{only['id']}", headers=headers)
    assert r.status_code == 200, r.text
    assert _stamp(client, headers, film["id"]) is None


def test_reverting_a_film_to_want_to_watch_clears_its_stamp(client, alice):
    _, headers = alice
    film = _completed_film(client, headers)
    client.patch(f"/media/{film['id']}", json={"status": "want_to_watch"}, headers=headers)
    assert _stamp(client, headers, film["id"]) is None


def test_resending_the_same_progress_does_not_move_the_stamp(client, alice):
    item, headers = make_show(client, alice)
    client.patch(f"/media/{item['id']}", json={"episodes_watched": 1}, headers=headers)
    _set_stamp(item["id"], datetime(2020, 1, 1, tzinfo=UTC))
    r = client.patch(f"/media/{item['id']}", json={"episodes_watched": 1}, headers=headers)
    assert r.status_code == 200, r.text
    assert _stamp(client, headers, item["id"]).startswith("2020-01-01")


def test_a_changed_progress_value_moves_the_stamp(client, alice):
    item, headers = make_show(client, alice)
    client.patch(f"/media/{item['id']}", json={"episodes_watched": 1}, headers=headers)
    _set_stamp(item["id"], datetime(2020, 1, 1, tzinfo=UTC))
    client.patch(f"/media/{item['id']}", json={"episodes_watched": 2}, headers=headers)
    assert not _stamp(client, headers, item["id"]).startswith("2020-01-01")
