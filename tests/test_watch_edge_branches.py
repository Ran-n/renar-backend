#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 12:59:40.921047
Revised: 2026/12/20 17:56:54.663736

Watch dates and places: the rarer branches.

A rewatch of an episode marked before initial events existed, an initial episode
event dated directly, a film finished after a newer rewatch, a place already named,
an unknown service on a rewatch, and a season sent without its episode (or the
reverse).
"""

from datetime import UTC, datetime, timedelta

import pytest
from _place_helpers import list_services

from renar_backend.catalog import watch_dates, watch_places
from renar_backend.catalog.watch_dates import Scope, WatchDateError, WatchMoment
from renar_backend.database import SessionLocal
from renar_backend.models import EpisodeWatch, LibraryEntry, WatchEvent, WatchScreen
from renar_backend.tmdb import watch_providers

OLD = datetime(2015, 6, 1, 20, 0, tzinfo=UTC)


@pytest.fixture(autouse=True)
def _fresh_provider_cache():
    watch_providers._cached = None
    yield
    watch_providers._cached = None


def _film(client, headers, status: str = "want_to_watch") -> int:
    r = client.post("/media", json={"media_type": "film", "title": "Edge Film", "status": status}, headers=headers)
    assert r.status_code == 201, r.text
    return r.json()["id"]


def _watched_episode(client, headers, when: str | None = None) -> int:
    show = client.post(
        "/media", json={"media_type": "tv_show", "title": "Edge Show", "total_episodes": 1}, headers=headers
    ).json()
    body = {"watched": True} | ({"watched_at": when} if when else {})
    r = client.put(f"/media/{show['id']}/episodes/1/1", json=body, headers=headers)
    assert r.status_code == 200, r.text
    return show["id"]


def _initial_event(db, item_id: int) -> WatchEvent:
    return db.query(WatchEvent).filter_by(media_item_id=item_id, is_initial=True).one()


def _drop_initial_event(item_id: int) -> None:
    """Like an episode marked before initial events were kept."""
    with SessionLocal() as db:
        db.delete(_initial_event(db, item_id))
        db.commit()


# ---------------------------------------------------------------------------
# watch_dates
# ---------------------------------------------------------------------------


def test_a_moment_without_a_time_zone_is_refused():
    with pytest.raises(WatchDateError, match="time zone"):
        watch_dates.check_moment(WatchMoment(datetime(2020, 1, 1, 20, 0)), datetime.now(UTC))


def test_a_film_never_watched_has_no_first_date_to_check_a_rewatch_against(client, alice):
    film_id = _film(client, alice[1])
    with SessionLocal() as db:
        watch_dates.check_rewatch_date(db, film_id, Scope(None, None), when=OLD)  # nothing to be before


def test_without_an_initial_event_a_rewatch_is_checked_against_the_episode_row(client, alice):
    show_id = _watched_episode(client, alice[1], when=OLD.isoformat())
    _drop_initial_event(show_id)
    with SessionLocal() as db:
        with pytest.raises(WatchDateError, match="before its first watch"):
            watch_dates.check_rewatch_date(db, show_id, Scope(1, 1), when=OLD - timedelta(days=1))
        watch_dates.check_rewatch_date(db, show_id, Scope(1, 1), when=OLD + timedelta(days=1))


def test_dating_an_initial_episode_event_also_dates_its_episode_row(client, alice):
    _, headers = alice
    show_id = _watched_episode(client, headers)
    with SessionLocal() as db:
        event_id = _initial_event(db, show_id).id
    r = client.patch(
        f"/media/{show_id}/rewatch-events/{event_id}/date", json={"watched_at": OLD.isoformat()}, headers=headers
    )
    assert r.status_code == 200, r.text
    with SessionLocal() as db:
        assert db.query(EpisodeWatch).filter_by(media_item_id=show_id).one().watched_at == OLD
        assert db.get(WatchEvent, event_id).watched_at == OLD


def test_an_initial_episode_event_whose_episode_row_is_gone_is_dated_alone(client, alice):
    show_id = _watched_episode(client, alice[1])
    with SessionLocal() as db:
        item = db.get(LibraryEntry, show_id)
        event = _initial_event(db, show_id)
        db.query(EpisodeWatch).filter_by(media_item_id=show_id).delete()
        watch_dates.set_event_date(db, item, event, moment=WatchMoment(OLD))
        assert event.watched_at == OLD
        db.rollback()


def test_finishing_a_film_after_a_newer_rewatch_keeps_the_first_watch_date(client, alice):
    _, headers = alice
    film_id = _film(client, headers, status="watching")
    with SessionLocal() as db:
        first = _initial_event(db, film_id)
        first_at = first.watched_at
        db.add(WatchEvent(media_item_id=film_id, watched_at=first_at + timedelta(hours=1)))
        db.commit()
    r = client.patch(f"/media/{film_id}", json={"status": "completed"}, headers=headers)
    assert r.status_code == 200, r.text
    with SessionLocal() as db:
        assert _initial_event(db, film_id).watched_at == first_at


# ---------------------------------------------------------------------------
# watch_places
# ---------------------------------------------------------------------------


@pytest.mark.parametrize("place", [{"screen": WatchScreen.cinema}, {"provider_id": 8}], ids=["screen", "platform"])
def test_a_moment_that_names_a_place_keeps_it(client, alice, place):
    film_id = _film(client, alice[1])
    moment = WatchMoment(OLD, **place)
    with SessionLocal() as db:
        assert watch_places.with_inherited_place(db, film_id, moment) is moment


def test_an_episode_without_an_initial_event_gets_its_place_on_the_row_alone(client, alice):
    _, headers = alice
    show_id = _watched_episode(client, headers)
    _drop_initial_event(show_id)
    r = client.put(
        f"/media/{show_id}/watch-place", json={"season": 1, "episode": 1, "screen": "cinema"}, headers=headers
    )
    assert r.status_code == 200, r.text
    with SessionLocal() as db:
        assert db.query(EpisodeWatch).filter_by(media_item_id=show_id).one().screen == WatchScreen.cinema


def test_an_unlisted_service_on_a_rewatch_event_is_422(client, alice, monkeypatch):
    _, headers = alice
    list_services(monkeypatch, {8})
    show_id = _watched_episode(client, headers)
    with SessionLocal() as db:
        event_id = _initial_event(db, show_id).id
    r = client.put(
        f"/media/{show_id}/rewatch-events/{event_id}/place",
        json={"provider_id": 999_004},
        headers=headers,
    )
    assert r.status_code == 422
    assert r.json()["detail"] == "Unknown streaming service"


@pytest.mark.parametrize("scope", [{"season": 1}, {"episode": 1}], ids=["season-only", "episode-only"])
def test_season_and_episode_come_together(client, alice, scope):
    _, headers = alice
    show_id = _watched_episode(client, headers)
    r = client.put(f"/media/{show_id}/watch-place", json={**scope, "screen": "tv"}, headers=headers)
    assert r.status_code == 422
    assert r.json()["detail"] == "season and episode must be given together"
