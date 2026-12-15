#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 04:40:13.759365
Revised: 2026/12/14 04:40:13.759365

Adding a TV show straight to "completed" (POST /media) gives the same rows as
setting it to "completed" afterwards (PATCH /media/{id}): every aired episode is
marked watched, and no whole-show watch event is made for a show. Regression:
the POST made a show-level WatchEvent and marked no episode.
"""

import pytest
from _episode_helpers import _watched
from _season_helpers import FUTURE, PAST, _catalog, _show

pytestmark = pytest.mark.regression


@pytest.fixture
def show_title(client, alice):
    """The show's catalog title, with two aired episodes and one unaired, seeded through alice's entry."""
    _, headers = alice
    item = _show(client, headers, status="want_to_watch")
    _catalog(item["id"], (1, 1, PAST), (1, 2, PAST), (2, 1, FUTURE))
    return item["title_id"]


def _add_show(client, headers, **fields) -> dict:
    r = client.post("/media", json={"media_type": "tv_show", "title": "Dark", **fields}, headers=headers)
    assert r.status_code == 201, r.text
    return r.json()


def _whole_show_events(client, headers, item_id: int) -> list:
    return client.get(f"/media/{item_id}/rewatch-events", headers=headers).json()


def test_adding_as_completed_marks_the_aired_episodes_like_patch_does(client, alice, bob, show_title, make_user):
    _, bob_headers = bob
    _, carol_headers = make_user("carol")
    posted = _add_show(client, bob_headers, status="completed", title_id=show_title)
    patched = _add_show(client, carol_headers, status="want_to_watch", title_id=show_title)
    r = client.patch(f"/media/{patched['id']}", json={"status": "completed"}, headers=carol_headers)
    assert r.status_code == 200, r.text
    assert _watched(client, bob_headers, posted["id"]) == [(1, 1), (1, 2)]
    assert _watched(client, carol_headers, patched["id"]) == _watched(client, bob_headers, posted["id"])
    assert r.json()["status"] == "completed"
    assert (r.json()["episodes_watched"], posted["status"]) == (2, "completed")
    assert _whole_show_events(client, bob_headers, posted["id"]) == []
    assert _whole_show_events(client, carol_headers, patched["id"]) == []


def test_adding_as_watching_makes_no_whole_show_event(client, bob, show_title):
    _, bob_headers = bob
    item = _add_show(client, bob_headers, status="watching", title_id=show_title)
    assert _watched(client, bob_headers, item["id"]) == []
    assert _whole_show_events(client, bob_headers, item["id"]) == []


def test_adding_as_completed_with_its_own_count_keeps_the_count(client, bob, show_title):
    """An explicit episodes_watched wins over the backfill, as it does on PATCH."""
    _, bob_headers = bob
    item = _add_show(client, bob_headers, status="completed", episodes_watched=1, title_id=show_title)
    assert _watched(client, bob_headers, item["id"]) == []
    assert item["episodes_watched"] == 1


def test_adding_a_film_as_completed_still_records_its_first_watch(client, bob):
    _, bob_headers = bob
    film = _add_show(client, bob_headers, media_type="film", title="Heat", status="completed")
    events = _whole_show_events(client, bob_headers, film["id"])
    assert [e["is_initial"] for e in events] == [True]
