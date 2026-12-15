#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 03:35:38.686327
Revised: 2026/12/14 03:58:55.378804

Refusals and dates of the library's own writes (routers/media.py):

- PATCH /media/{id} with ``title_id: null`` is a 422 (it used to be ignored and answer 200).
- A watch-place request the server refuses (a 422 for its season and episode, or a 404 for a
  watch never made or another user's event) asks TMDB for nothing: the service is looked up
  only once the request is known to be valid.
- A finished book's diary date is the day it was finished: a later page edit doesn't move it,
  while the same edit on a book still being read does.
"""

from datetime import datetime

import pytest
from _book_helpers import book_title_id
from _catalog_helpers import catalog_title_id

from renar_backend.tmdb import watch_providers

pytestmark = pytest.mark.regression

LISTED_SERVICE = 8


@pytest.fixture
def service_lookups(monkeypatch) -> list[int]:
    """Records every streaming-service lookup a watch-place request makes (TMDB's list)."""
    calls: list[int] = []

    def spy(db, provider_id: int):
        calls.append(provider_id)
        return None

    monkeypatch.setattr(watch_providers, "ensure_listed_provider", spy)
    return calls


def _add(client, headers, body: dict) -> dict:
    r = client.post("/media", json=body, headers=headers)
    assert r.status_code == 201, r.text
    return r.json()


def test_a_null_title_id_is_refused_and_leaves_the_entry_alone(client, alice):
    _, headers = alice
    film = _add(client, headers, {"media_type": "film", "title_id": catalog_title_id("film", 949, "Heat")})
    r = client.patch(f"/media/{film['id']}", json={"title_id": None}, headers=headers)
    assert r.status_code == 422, r.text
    assert client.get(f"/media/{film['id']}", headers=headers).json()["title_id"] == film["title_id"]


def test_a_show_watch_place_with_a_season_but_no_episode_asks_tmdb_nothing(client, alice, service_lookups):
    _, headers = alice
    show = _add(client, headers, {"media_type": "tv_show", "title_id": catalog_title_id("tv_show", 70523, "Dark")})
    body = {"season": 1, "place": "streaming", "provider_id": LISTED_SERVICE}
    r = client.put(f"/media/{show['id']}/watch-place", json=body, headers=headers)
    assert (r.status_code, r.json()["detail"]) == (422, "season and episode must be given together")
    assert service_lookups == []


def test_a_show_watch_place_without_season_or_episode_asks_tmdb_nothing(client, alice, service_lookups):
    _, headers = alice
    show = _add(client, headers, {"media_type": "tv_show", "title_id": catalog_title_id("tv_show", 70523, "Dark")})
    body = {"place": "streaming", "provider_id": LISTED_SERVICE}
    r = client.put(f"/media/{show['id']}/watch-place", json=body, headers=headers)
    assert (r.status_code, r.json()["detail"]) == (422, "A show needs a season and an episode")
    assert service_lookups == []


def test_a_film_never_watched_is_a_404_and_asks_tmdb_nothing(client, alice, service_lookups):
    _, headers = alice
    film = _add(client, headers, {"media_type": "film", "title_id": catalog_title_id("film", 949, "Heat")})
    body = {"place": "streaming", "provider_id": LISTED_SERVICE}
    r = client.put(f"/media/{film['id']}/watch-place", json=body, headers=headers)
    assert r.status_code == 404
    assert service_lookups == []


def test_a_rewatch_place_for_an_event_not_of_this_entry_is_a_404_and_asks_tmdb_nothing(client, alice, service_lookups):
    _, headers = alice
    film = _add(client, headers, {"media_type": "film", "title_id": catalog_title_id("film", 949, "Heat")})
    body = {"place": "streaming", "provider_id": LISTED_SERVICE}
    r = client.put(f"/media/{film['id']}/rewatch-events/999999/place", json=body, headers=headers)
    assert r.status_code == 404
    assert service_lookups == []


def test_a_page_edit_does_not_move_a_finished_books_diary_date(client, alice):
    """Regression: any progress edit stamped last_watched_at, which is the diary date of a
    finished book, so reading one more page moved the book to that day."""
    _, headers = alice
    book = _add(
        client,
        headers,
        {"media_type": "book", "title": "Finished", "title_id": book_title_id(page_count=300), "status": "completed"},
    )
    finished_on = client.get(f"/media/{book['id']}", headers=headers).json()["last_watched_at"]
    assert finished_on is not None

    r = client.patch(f"/media/{book['id']}", json={"pages_read": 120}, headers=headers)

    assert r.status_code == 200, r.text
    assert r.json()["last_watched_at"] == finished_on


def test_re_marking_a_finished_book_finished_with_pages_keeps_its_date(client, alice):
    """The finished book's status set to completed again, in the same PATCH as its pages, is not a new watch."""
    _, headers = alice
    book = _add(
        client,
        headers,
        {"media_type": "book", "title": "Finished", "title_id": book_title_id(page_count=300), "status": "completed"},
    )
    finished_on = client.get(f"/media/{book['id']}", headers=headers).json()["last_watched_at"]

    r = client.patch(f"/media/{book['id']}", json={"status": "completed", "pages_read": 120}, headers=headers)

    assert r.status_code == 200, r.text
    assert r.json()["last_watched_at"] == finished_on


def test_a_page_edit_moves_the_date_of_a_book_still_being_read(client, alice):
    _, headers = alice
    book = _add(
        client,
        headers,
        {"media_type": "book", "title": "Reading", "title_id": book_title_id(page_count=300), "status": "watching"},
    )
    started_on = client.get(f"/media/{book['id']}", headers=headers).json()["last_watched_at"]

    r = client.patch(f"/media/{book['id']}", json={"pages_read": 120}, headers=headers)

    assert r.status_code == 200, r.text
    assert datetime.fromisoformat(r.json()["last_watched_at"]) > datetime.fromisoformat(started_on)


def test_a_finished_film_marked_finished_again_keeps_its_last_watched_date(client, alice):
    """Regression: the status a film already had, sent again, stamped last_watched_at as a new watch."""
    _, headers = alice
    film = _add(client, headers, {"media_type": "film", "title_id": catalog_title_id("film", 950, "Ronin")})
    first = client.patch(f"/media/{film['id']}", json={"status": "completed"}, headers=headers)
    assert first.status_code == 200, first.text
    watched_on = first.json()["last_watched_at"]
    assert watched_on is not None

    r = client.patch(f"/media/{film['id']}", json={"status": "completed"}, headers=headers)

    assert r.status_code == 200, r.text
    assert r.json()["last_watched_at"] == watched_on
