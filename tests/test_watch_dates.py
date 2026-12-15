#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 09:11:06.223288
Revised: 2026/12/14 18:25:15.210116

Setting and correcting a watch's date (item 60): the PUT/POST date fields, the
two PATCH routes, the refusals, and that last_watched_at and the cached grade
follow the newest watch.
"""

from datetime import UTC, datetime, timedelta

import pytest

from renar_backend.database import SessionLocal
from renar_backend.models import EpisodeWatch, LibraryEntry, WatchEvent
from renar_backend.schemas import OWNER_ONLY_ENTRY_FIELDS
from renar_backend.schemas.media import redact_for

pytestmark = pytest.mark.regression

OLD = "2015-06-01T20:00:00+00:00"
RECENT = "2020-06-01T20:00:00+00:00"


def _show(client, headers, total: int = 2) -> dict:
    r = client.post(
        "/media", json={"media_type": "tv_show", "title": "Dated", "total_episodes": total}, headers=headers
    )
    assert r.status_code == 201, r.text
    return r.json()


def _film(client, headers, status: str = "want_to_watch") -> dict:
    r = client.post("/media", json={"media_type": "film", "title": "Old Film", "status": status}, headers=headers)
    assert r.status_code == 201, r.text
    return r.json()


def _entry(client, headers, item_id: int) -> dict:
    return client.get(f"/media/{item_id}", headers=headers).json()


def _put_watch(client, headers, item_id: int, *, episode: int, **body) -> None:
    r = client.put(f"/media/{item_id}/episodes/1/{episode}", json={"watched": True, **body}, headers=headers)
    assert r.status_code == 200, r.text


def _events(item_id: int) -> list[WatchEvent]:
    db = SessionLocal()
    try:
        rows = db.query(WatchEvent).filter(WatchEvent.media_item_id == item_id).order_by(WatchEvent.id).all()
        for row in rows:
            db.expunge(row)
        return rows
    finally:
        db.close()


def _loaded(item_id: int) -> LibraryEntry:
    db = SessionLocal()
    try:
        entry = db.get(LibraryEntry, item_id)
        db.expunge(entry)
        return entry
    finally:
        db.close()


def _episode_rows(item_id: int) -> list[EpisodeWatch]:
    db = SessionLocal()
    try:
        rows = db.query(EpisodeWatch).filter(EpisodeWatch.media_item_id == item_id).order_by(EpisodeWatch.id).all()
        for row in rows:
            db.expunge(row)
        return rows
    finally:
        db.close()


def test_an_episode_marked_with_a_date_keeps_that_date(client, alice):
    _, headers = alice
    show = _show(client, headers)
    _put_watch(client, headers, show["id"], episode=1, watched_at=OLD, utc_offset_minutes=120)
    episode = _episode_rows(show["id"])[0]
    assert episode.watched_at == datetime(2015, 6, 1, 20, 0, tzinfo=UTC)
    assert episode.utc_offset_minutes == 120
    assert _events(show["id"])[0].watched_at == datetime(2015, 6, 1, 20, 0, tzinfo=UTC)


def test_a_date_on_an_already_watched_episode_is_ignored(client, alice):
    _, headers = alice
    show = _show(client, headers)
    _put_watch(client, headers, show["id"], episode=1)
    before = _episode_rows(show["id"])[0].watched_at
    _put_watch(client, headers, show["id"], episode=1, rating=80, watched_at=OLD)
    assert _episode_rows(show["id"])[0].watched_at == before


def test_a_film_can_be_dated_to_2015_and_is_listed_there(client, alice):
    _, headers = alice
    film = _film(client, headers, status="completed")
    r = client.patch(
        f"/media/{film['id']}/watch-date",
        json={"watched_at": OLD, "utc_offset_minutes": 0},
        headers=headers,
    )
    assert r.status_code == 200, r.text
    stamp = datetime.fromisoformat(_entry(client, headers, film["id"])["last_watched_at"])
    assert stamp == datetime(2015, 6, 1, 20, 0, tzinfo=UTC)
    diary = client.get("/diary", params={"from": "2015-06-01", "to": "2015-06-01", "utc_offset": 0}, headers=headers)
    assert [row["title"] for row in diary.json()] == ["Old Film"]


def test_a_completed_film_with_no_event_gets_its_first_one(client, alice):
    _, headers = alice
    film = _film(client, headers, status="completed")
    db = SessionLocal()
    try:
        db.query(WatchEvent).filter(WatchEvent.media_item_id == film["id"]).delete()
        db.commit()
    finally:
        db.close()
    r = client.patch(f"/media/{film['id']}/watch-date", json={"watched_at": OLD}, headers=headers)
    assert r.status_code == 200, r.text
    events = _events(film["id"])
    assert len(events) == 1
    assert events[0].is_initial is True


def test_a_film_not_watched_is_not_found(client, alice):
    _, headers = alice
    film = _film(client, headers)
    r = client.patch(f"/media/{film['id']}/watch-date", json={"watched_at": OLD}, headers=headers)
    assert r.status_code == 404


def test_an_episode_not_watched_is_not_found(client, alice):
    _, headers = alice
    show = _show(client, headers)
    r = client.patch(
        f"/media/{show['id']}/watch-date",
        json={"season": 1, "episode": 1, "watched_at": OLD},
        headers=headers,
    )
    assert r.status_code == 404


def test_a_show_without_season_and_episode_is_422(client, alice):
    _, headers = alice
    show = _show(client, headers)
    r = client.patch(f"/media/{show['id']}/watch-date", json={"watched_at": OLD}, headers=headers)
    assert r.status_code == 422


def test_only_one_of_season_and_episode_is_422(client, alice):
    _, headers = alice
    show = _show(client, headers)
    r = client.patch(f"/media/{show['id']}/watch-date", json={"season": 1, "watched_at": OLD}, headers=headers)
    assert r.status_code == 422


def test_an_imported_episode_without_an_event_is_dated_alone(client, alice):
    _, headers = alice
    show = _show(client, headers)
    _put_watch(client, headers, show["id"], episode=1)
    db = SessionLocal()
    try:
        db.query(WatchEvent).filter(WatchEvent.media_item_id == show["id"]).delete()
        db.commit()
    finally:
        db.close()
    r = client.patch(
        f"/media/{show['id']}/watch-date",
        json={"season": 1, "episode": 1, "watched_at": OLD},
        headers=headers,
    )
    assert r.status_code == 200, r.text
    assert _episode_rows(show["id"])[0].watched_at == datetime(2015, 6, 1, 20, 0, tzinfo=UTC)
    assert _events(show["id"]) == []


def test_naive_dates_are_refused(client, alice):
    _, headers = alice
    film = _film(client, headers, status="completed")
    r = client.patch(f"/media/{film['id']}/watch-date", json={"watched_at": "2015-06-01T20:00:00"}, headers=headers)
    assert r.status_code == 422


def test_dates_before_1900_are_refused(client, alice):
    _, headers = alice
    film = _film(client, headers, status="completed")
    r = client.patch(
        f"/media/{film['id']}/watch-date", json={"watched_at": "1899-12-31T23:00:00+00:00"}, headers=headers
    )
    assert r.status_code == 422


def test_dates_more_than_five_minutes_ahead_are_refused(client, alice):
    _, headers = alice
    film = _film(client, headers, status="completed")
    ahead = (datetime.now(UTC) + timedelta(minutes=30)).isoformat()
    assert (
        client.patch(f"/media/{film['id']}/watch-date", json={"watched_at": ahead}, headers=headers).status_code == 422
    )
    near = (datetime.now(UTC) + timedelta(minutes=2)).isoformat()
    assert (
        client.patch(f"/media/{film['id']}/watch-date", json={"watched_at": near}, headers=headers).status_code == 200
    )


def test_a_date_before_the_air_date_is_allowed(client, alice):
    _, headers = alice
    show = _show(client, headers)
    _put_watch(client, headers, show["id"], episode=1, watched_at=OLD)
    assert len(_episode_rows(show["id"])) == 1


def test_a_first_watch_later_than_a_rewatch_is_refused(client, alice):
    _, headers = alice
    film = _film(client, headers, status="completed")
    client.post(f"/media/{film['id']}/rewatch", json={}, headers=headers)
    first, rewatch = _events(film["id"])[0], _events(film["id"])[-1]
    moves = [(first, "2010-01-01"), (rewatch, "2016-01-01")]
    for event, day in moves:
        r = client.patch(
            f"/media/{film['id']}/rewatch-events/{event.id}/date",
            json={"watched_at": f"{day}T00:00:00+00:00"},
            headers=headers,
        )
        assert r.status_code == 200, r.text
    r = client.patch(
        f"/media/{film['id']}/rewatch-events/{first.id}/date",
        json={"watched_at": "2017-01-01T00:00:00+00:00"},
        headers=headers,
    )
    assert r.status_code == 422


def test_a_rewatch_before_its_first_watch_is_refused(client, alice):
    _, headers = alice
    film = _film(client, headers, status="completed")
    first = _events(film["id"])[0]
    client.post(f"/media/{film['id']}/rewatch", json={}, headers=headers)
    rewatch = [e for e in _events(film["id"]) if e.id != first.id][0]
    r = client.patch(
        f"/media/{film['id']}/rewatch-events/{rewatch.id}/date",
        json={"watched_at": "2010-01-01T00:00:00+00:00"},
        headers=headers,
    )
    assert r.status_code == 422


def test_another_users_watch_is_not_found(client, alice, bob):
    _, a = alice
    _, b = bob
    film = _film(client, a, status="completed")
    r = client.patch(f"/media/{film['id']}/watch-date", json={"watched_at": OLD}, headers=b)
    assert r.status_code == 404
    assert client.patch(f"/media/{film['id']}/watch-date", json={"watched_at": OLD}).status_code == 401


def test_unmarking_an_old_episode_does_not_move_its_show(client, alice):
    """Unmarking an old episode leaves the show where its newest remaining watch puts it."""
    _, headers = alice
    old_show = _show(client, headers)
    _put_watch(client, headers, old_show["id"], episode=1, watched_at=OLD)
    _put_watch(client, headers, old_show["id"], episode=2, watched_at=RECENT)
    before = _entry(client, headers, old_show["id"])["last_watched_at"]
    client.put(f"/media/{old_show['id']}/episodes/1/1", json={"watched": False}, headers=headers)
    assert _entry(client, headers, old_show["id"])["last_watched_at"] == before


def test_unmarking_the_only_watch_clears_the_show_stamp(client, alice):
    """With no watch left the stamp is cleared, not kept at the removed watch's date."""
    _, headers = alice
    old_show = _show(client, headers)
    _put_watch(client, headers, old_show["id"], episode=1, watched_at=OLD)
    client.put(f"/media/{old_show['id']}/episodes/1/1", json={"watched": False}, headers=headers)
    assert _entry(client, headers, old_show["id"])["last_watched_at"] is None


def test_grading_an_old_episode_does_not_move_its_show(client, alice):
    _, headers = alice
    show = _show(client, headers)
    _put_watch(client, headers, show["id"], episode=1, watched_at=OLD)
    before = _entry(client, headers, show["id"])["last_watched_at"]
    client.put(f"/media/{show['id']}/episodes/1/1", json={"watched": True, "rating": 70}, headers=headers)
    assert _entry(client, headers, show["id"])["last_watched_at"] == before


def test_last_watched_moves_back_when_the_newest_watch_is_dated_earlier(client, alice):
    _, headers = alice
    film = _film(client, headers, status="completed")
    client.post(f"/media/{film['id']}/rewatch", json={}, headers=headers)
    first, rewatch = _events(film["id"])[0], _events(film["id"])[-1]
    for event, day in ((first, "2010-01-01"), (rewatch, "2016-01-01")):
        client.patch(
            f"/media/{film['id']}/rewatch-events/{event.id}/date",
            json={"watched_at": f"{day}T00:00:00+00:00"},
            headers=headers,
        )
    assert datetime.fromisoformat(_entry(client, headers, film["id"])["last_watched_at"]) == datetime(
        2016, 1, 1, tzinfo=UTC
    )
    client.patch(
        f"/media/{film['id']}/rewatch-events/{rewatch.id}/date",
        json={"watched_at": "2012-01-01T00:00:00+00:00"},
        headers=headers,
    )
    assert datetime.fromisoformat(_entry(client, headers, film["id"])["last_watched_at"]) == datetime(
        2012, 1, 1, tzinfo=UTC
    )


def test_the_cached_grade_follows_the_newest_watch(client, alice):
    _, headers = alice
    film = _film(client, headers, status="completed")
    client.post(f"/media/{film['id']}/rewatch", json={}, headers=headers)
    client.post(f"/media/{film['id']}/rewatch", json={}, headers=headers)
    first, middle, newest = _events(film["id"])[0], _events(film["id"])[1], _events(film["id"])[2]
    dates = {first.id: "2010-01-01", middle.id: "2020-01-01", newest.id: "2025-01-01"}
    for event_id, day in dates.items():
        client.patch(
            f"/media/{film['id']}/rewatch-events/{event_id}/date",
            json={"watched_at": f"{day}T00:00:00+00:00"},
            headers=headers,
        )
    client.patch(f"/media/{film['id']}/rewatch-events/{middle.id}", json={"rating": 90}, headers=headers)
    client.patch(f"/media/{film['id']}/rewatch-events/{newest.id}", json={"rating": 60}, headers=headers)
    assert _entry(client, headers, film["id"])["rating"] == 60
    client.patch(
        f"/media/{film['id']}/rewatch-events/{newest.id}/date",
        json={"watched_at": "2012-01-01T00:00:00+00:00"},
        headers=headers,
    )
    assert _entry(client, headers, film["id"])["rating"] == 90


def test_a_date_with_an_offset_is_kept(client, alice):
    _, headers = alice
    film = _film(client, headers, status="completed")
    client.patch(
        f"/media/{film['id']}/watch-date",
        json={"watched_at": OLD, "utc_offset_minutes": -300},
        headers=headers,
    )
    assert _events(film["id"])[0].utc_offset_minutes == -300


def test_a_rewatch_date_in_the_body_is_used(client, alice):
    _, headers = alice
    show = _show(client, headers, total=1)
    _put_watch(client, headers, show["id"], episode=1)
    url = f"/media/{show['id']}/rewatch"
    ahead = client.post(
        url, json={"season": 1, "episode": 1, "watched_at": "2030-01-01T00:00:00+00:00"}, headers=headers
    )
    assert ahead.status_code == 422  # more than 5 minutes ahead
    before_first = client.post(url, json={"season": 1, "episode": 1, "watched_at": OLD}, headers=headers)
    assert before_first.status_code == 422  # before the first watch
    soon = (datetime.now(UTC) + timedelta(minutes=1)).isoformat()
    ok = client.post(url, json={"season": 1, "episode": 1, "watched_at": soon}, headers=headers)
    assert ok.status_code == 200, ok.text


def test_rewatch_edit_routes_are_refused_for_other_users(client, alice, bob):
    _, a = alice
    _, b = bob
    film = _film(client, a, status="completed")
    event = _events(film["id"])[0]
    r = client.patch(f"/media/{film['id']}/rewatch-events/{event.id}/date", json={"watched_at": OLD}, headers=b)
    assert r.status_code == 404
    unknown = client.patch(f"/media/{film['id']}/rewatch-events/999999/date", json={"watched_at": OLD}, headers=a)
    assert unknown.status_code == 404


def test_last_watched_is_private_to_the_owner(client, alice, bob):
    alice_user, a = alice
    _, b = bob
    film = _film(client, a, status="completed")
    with SessionLocal() as db:
        entry = db.get(LibraryEntry, film["id"])
        assert redact_for(alice_user["id"], entry).last_watched_at is not None
        assert redact_for(bob[0]["id"], entry).last_watched_at is None
    assert "last_watched_at" in OWNER_ONLY_ENTRY_FIELDS


@pytest.mark.parametrize("seed", range(6))
def test_last_watched_is_the_newest_watch_after_any_sequence_of_marks_and_edits(client, alice, seed):
    """After any mix of marking, unmarking, grading and re-dating episodes,
    last_watched_at is the newest watch left (or the stamp stays when none is)."""
    import random

    rng = random.Random(seed)
    _, headers = alice
    show = _show(client, headers, total=3)
    for step in range(14):
        episode = rng.randint(1, 3)
        choice = rng.random()
        if choice < 0.4:
            _put_watch(client, headers, show["id"], episode=episode)
        elif choice < 0.6:
            client.put(f"/media/{show['id']}/episodes/1/{episode}", json={"watched": False}, headers=headers)
        elif choice < 0.8:
            client.put(
                f"/media/{show['id']}/episodes/1/{episode}", json={"watched": True, "rating": 50}, headers=headers
            )
        else:
            when = (datetime.now(UTC) - timedelta(days=rng.randint(1, 900))).isoformat()
            client.patch(
                f"/media/{show['id']}/watch-date",
                json={"season": 1, "episode": episode, "watched_at": when},
                headers=headers,
            )
        watches = [w.watched_at for w in _episode_rows(show["id"])]
        raw = _entry(client, headers, show["id"])["last_watched_at"]
        stamp = None if raw is None else datetime.fromisoformat(raw)
        if watches:
            assert stamp == max(watches), f"step {step}"
