#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/07/07 13:25:17.529415
Revised: 2026/12/15 10:04:37.664883

Notification center + the new-episode checker (with an injected TMDB fetch).
"""

from datetime import timedelta

from _catalog_helpers import catalog_title_id
from _events_helpers import InlineLoop
from fastapi import HTTPException

from renar_backend.database import SessionLocal
from renar_backend.models import LibraryEntry, Notification, Title, WatchStatus, utc_today
from renar_backend.social import notifier
from renar_backend.social.notifier import check_new_episodes, check_upcoming_films


def _seed_notification(user_id: int, **overrides) -> int:
    db = SessionLocal()
    try:
        n = Notification(user_id=user_id, title="New episode: Dark", body="S01E01", **overrides)
        db.add(n)
        db.commit()
        return n.id
    finally:
        db.close()


# ---------- endpoints ----------


def test_list_empty(client, alice):
    _, headers = alice
    assert client.get("/notifications", headers=headers).json() == []
    assert client.get("/notifications/unread_count", headers=headers).json() == {"count": 0}


def test_list_and_unread_count(client, alice):
    user, headers = alice
    _seed_notification(user["id"])
    listed = client.get("/notifications", headers=headers).json()
    assert len(listed) == 1
    assert listed[0]["title"] == "New episode: Dark"
    assert listed[0]["read"] is False
    assert client.get("/notifications/unread_count", headers=headers).json() == {"count": 1}


def test_mark_read(client, alice):
    user, headers = alice
    nid = _seed_notification(user["id"])
    assert client.post(f"/notifications/{nid}/read", headers=headers).status_code == 204
    assert client.get("/notifications", headers=headers).json()[0]["read"] is True
    assert client.get("/notifications/unread_count", headers=headers).json() == {"count": 0}


def test_unread_only_filter(client, alice):
    user, headers = alice
    nid = _seed_notification(user["id"], season=1, episode=1)
    _seed_notification(user["id"], season=1, episode=2)
    client.post(f"/notifications/{nid}/read", headers=headers)
    unread = client.get("/notifications", params={"unread_only": True}, headers=headers).json()
    assert len(unread) == 1
    assert unread[0]["read"] is False


def test_read_all(client, alice):
    user, headers = alice
    _seed_notification(user["id"], season=1, episode=1)
    _seed_notification(user["id"], season=1, episode=2)
    assert client.post("/notifications/read_all", headers=headers).status_code == 204
    assert client.get("/notifications/unread_count", headers=headers).json() == {"count": 0}


def test_delete_notification(client, alice):
    user, headers = alice
    nid = _seed_notification(user["id"])
    assert client.delete(f"/notifications/{nid}", headers=headers).status_code == 204
    assert client.get("/notifications", headers=headers).json() == []


def test_delete_all_notifications(client, alice):
    user, headers = alice
    _seed_notification(user["id"], season=1, episode=1)
    _seed_notification(user["id"], season=1, episode=2)
    assert client.delete("/notifications", headers=headers).status_code == 204
    assert client.get("/notifications", headers=headers).json() == []


def test_delete_all_notifications_does_not_affect_other_users(client, alice, bob):
    alice_user, alice_headers = alice
    bob_user, bob_headers = bob
    _seed_notification(alice_user["id"])
    _seed_notification(bob_user["id"])
    assert client.delete("/notifications", headers=alice_headers).status_code == 204
    assert client.get("/notifications", headers=alice_headers).json() == []
    assert len(client.get("/notifications", headers=bob_headers).json()) == 1


def test_other_users_notification_not_found(client, alice, bob):
    alice_user, _ = alice
    _, bob_headers = bob
    nid = _seed_notification(alice_user["id"])
    assert client.post(f"/notifications/{nid}/read", headers=bob_headers).status_code == 404
    assert client.delete(f"/notifications/{nid}", headers=bob_headers).status_code == 404


def test_missing_notification_not_found(client, alice):
    _, headers = alice
    assert client.post("/notifications/9999/read", headers=headers).status_code == 404
    assert client.delete("/notifications/9999", headers=headers).status_code == 404


# ---------- new-episode checker ----------


def _tracked_show(client, headers) -> dict:
    r = client.post(
        "/media",
        json={"media_type": "tv_show", "title_id": catalog_title_id("tv_show", 70523, "Dark"), "status": "watching"},
        headers=headers,
    )
    assert r.status_code == 201, r.text
    return r.json()


def _fake_fetch(air_date: str):
    def fetch(tmdb_id: int) -> dict:
        return {
            "name": "Dark",
            "last_episode_to_air": {
                "air_date": air_date,
                "season_number": 2,
                "episode_number": 3,
                "name": "Ghosts",
            },
        }

    return fetch


def test_checker_notifies_about_recent_episode(client, alice):
    from renar_backend import events

    user, headers = alice
    _tracked_show(client, headers)
    aired = (utc_today() - timedelta(days=1)).isoformat()
    queue = events.subscribe(user["id"], InlineLoop())
    try:
        db = SessionLocal()
        try:
            assert check_new_episodes(db, fetch=_fake_fetch(aired)) == 1
            # a second run must not create a duplicate
            assert check_new_episodes(db, fetch=_fake_fetch(aired)) == 0
        finally:
            db.close()

        listed = client.get("/notifications", headers=headers).json()
        assert len(listed) == 1
        assert listed[0]["kind"] == "new_episode"
        assert (listed[0]["season"], listed[0]["episode"]) == (2, 3)

        # a real new-episode notification must fan out to the user's other open
        # sessions (see events.py) so a second tab's bell updates immediately —
        # the no-duplicate second run must not fire a second event.
        assert queue.get_nowait() == "notification_changed"
        assert queue.empty()
    finally:
        events.unsubscribe(user["id"], queue)


def test_checker_skips_old_future_and_malformed_air_dates(client, alice):
    _, headers = alice
    _tracked_show(client, headers)
    db = SessionLocal()
    try:
        old = (utc_today() - timedelta(days=30)).isoformat()
        future = (utc_today() + timedelta(days=7)).isoformat()
        for air in (old, future, "not-a-date"):
            assert check_new_episodes(db, fetch=_fake_fetch(air)) == 0
    finally:
        db.close()


def test_checker_skips_already_watched_episode(client, alice):
    _, headers = alice
    show = _tracked_show(client, headers)
    client.put(f"/media/{show['id']}/episodes/2/3", json={"watched": True}, headers=headers)
    aired = (utc_today() - timedelta(days=1)).isoformat()
    db = SessionLocal()
    try:
        assert check_new_episodes(db, fetch=_fake_fetch(aired)) == 0
    finally:
        db.close()


def test_checker_survives_fetch_failure(client, alice):
    _, headers = alice
    _tracked_show(client, headers)

    def broken_fetch(tmdb_id: int) -> dict:
        raise RuntimeError("TMDB down")

    db = SessionLocal()
    try:
        assert check_new_episodes(db, fetch=broken_fetch) == 0
    finally:
        db.close()


def test_checker_delinks_dead_tmdb_id_on_404(client, alice):
    """A 404 from TMDB means the id is gone — clear it for re-matching."""
    _, headers = alice
    _tracked_show(client, headers)

    def not_found_fetch(tmdb_id: int) -> dict:
        raise HTTPException(status_code=404, detail="Not found")

    db = SessionLocal()
    try:
        assert check_new_episodes(db, fetch=not_found_fetch) == 0
        title = db.query(Title).filter_by(title="Dark").one()
        assert title.tmdb_id is None
    finally:
        db.close()


def test_checker_skips_show_with_no_air_date(client, alice):
    """Missing air_date in last_episode_to_air must not create a notification."""
    _, headers = alice
    _tracked_show(client, headers)

    def fetch_no_air_date(tmdb_id: int) -> dict:
        return {
            "name": "Dark",
            "last_episode_to_air": {
                "air_date": None,
                "season_number": 2,
                "episode_number": 3,
                "name": "Episode",
            },
        }

    db = SessionLocal()
    try:
        assert check_new_episodes(db, fetch=fetch_no_air_date) == 0
    finally:
        db.close()


def test_checker_reactivates_completed_show_on_new_episode(client, alice):
    """A show parked as 'completed' must be flipped back to 'watching' when
    a new unwatched episode airs so it reappears on Home."""
    user, headers = alice
    show = _tracked_show(client, headers)

    # move to completed directly in the DB
    db = SessionLocal()
    try:
        db.get(LibraryEntry, show["id"]).status = WatchStatus.completed
        db.commit()
    finally:
        db.close()

    aired = (utc_today() - timedelta(days=1)).isoformat()
    db = SessionLocal()
    try:
        n = check_new_episodes(db, fetch=_fake_fetch(aired))
        assert n == 1
        entry = db.get(LibraryEntry, show["id"])
        assert entry.status == WatchStatus.watching
    finally:
        db.close()


def test_a_show_marked_completed_again_after_its_notification_stays_completed(client, alice):
    user, headers = alice
    show = _tracked_show(client, headers)
    aired = (utc_today() - timedelta(days=1)).isoformat()
    with SessionLocal() as db:
        assert check_new_episodes(db, fetch=_fake_fetch(aired)) == 1
        db.get(LibraryEntry, show["id"]).status = WatchStatus.completed  # the user parks it again
        db.commit()
        assert check_new_episodes(db, fetch=_fake_fetch(aired)) == 0
        assert db.get(LibraryEntry, show["id"]).status == WatchStatus.completed


# ---------- one title's trouble stays its own ----------


def _second_show(client, headers) -> None:
    body = {"media_type": "tv_show", "title_id": catalog_title_id("tv_show", 60622, "Fargo"), "status": "watching"}
    assert client.post("/media", json=body, headers=headers).status_code == 201


def _delete_title(tmdb_id: int) -> None:
    with SessionLocal() as other:
        title = other.query(Title).filter_by(tmdb_id=tmdb_id).one()
        other.query(LibraryEntry).filter_by(title_id=title.id).delete()
        other.delete(title)
        other.commit()


def test_checker_goes_on_after_a_title_that_cannot_be_stored(client, alice, monkeypatch):
    """A payload store_details chokes on (or a failed flush) used to end the
    whole scan, so every show after it went unchecked."""
    _, headers = alice
    _tracked_show(client, headers)
    _second_show(client, headers)
    aired = (utc_today() - timedelta(days=1)).isoformat()
    real, seen = notifier.store_details, []

    def first_fails(db, title, data):
        seen.append(title.id)
        if len(seen) == 1:
            db.add(Notification(user_id=-1, kind="new_episode", title="x", body="x"))
            db.flush()  # foreign key violation: the session is unusable until rolled back
        return real(db, title, data)

    monkeypatch.setattr(notifier, "store_details", first_fails)
    with SessionLocal() as db:
        assert check_new_episodes(db, fetch=_fake_fetch(aired)) == 1
    assert len(seen) == 2


def test_checker_skips_a_title_deleted_while_it_was_fetched(client, alice):
    _, headers = alice
    _tracked_show(client, headers)
    _second_show(client, headers)
    aired = (utc_today() - timedelta(days=1)).isoformat()

    def fetch(tmdb_id: int) -> dict:
        if tmdb_id == 70523:
            _delete_title(70523)
        return _fake_fetch(aired)(tmdb_id)

    with SessionLocal() as db:
        assert check_new_episodes(db, fetch=fetch) == 1
    assert len(client.get("/notifications", headers=headers).json()) == 1


def test_checker_skips_a_failed_fetch_of_a_title_deleted_meanwhile(client, alice, caplog):
    _, headers = alice
    _tracked_show(client, headers)

    def fetch(tmdb_id: int) -> dict:
        _delete_title(tmdb_id)
        raise HTTPException(status_code=404, detail="Not found")

    with SessionLocal() as db:
        assert check_new_episodes(db, fetch=fetch) == 0
    assert "new-episode check failed" not in caplog.text


def test_checker_does_not_store_details_under_a_relinked_title(client, alice):
    _, headers = alice
    _tracked_show(client, headers)
    aired = (utc_today() - timedelta(days=1)).isoformat()

    def fetch(tmdb_id: int) -> dict:
        with SessionLocal() as other:
            other.query(Title).filter_by(tmdb_id=tmdb_id).update({"tmdb_id": 999})
            other.commit()
        return _fake_fetch(aired)(tmdb_id) | {"overview": "the old show's"}

    with SessionLocal() as db:
        assert check_new_episodes(db, fetch=fetch) == 0
        assert db.query(Title).filter_by(tmdb_id=999).one().overview is None


def test_film_check_goes_on_after_a_failing_title(client, alice, monkeypatch):
    _, headers = alice
    for tmdb_id in (1, 2):
        body = {
            "media_type": "film",
            "title_id": catalog_title_id("film", tmdb_id, f"Film {tmdb_id}"),
            "status": "want_to_watch",
        }
        assert client.post("/media", json=body, headers=headers).status_code == 201
    seen = []

    def first_fails(db, title, data):
        seen.append(title.tmdb_id)
        if len(seen) == 1:
            raise ValueError("malformed payload")

    monkeypatch.setattr(notifier, "store_details", first_fails)
    with SessionLocal() as db:
        assert check_upcoming_films(db, fetch=lambda tmdb_id: {}) == 1
    assert sorted(seen) == [1, 2]


def test_older_notifications_are_reachable_page_by_page(client, alice, monkeypatch):
    from renar_backend.routers import notifications as notifications_router

    monkeypatch.setattr(notifications_router, "NOTIFICATION_PAGE_SIZE", 2)
    user, headers = alice
    ids = [_seed_notification(user["id"]) for _ in range(3)]
    first = client.get("/notifications", headers=headers).json()
    rest = client.get("/notifications", params={"offset": 2}, headers=headers).json()
    assert sorted(n["id"] for n in first + rest) == sorted(ids)
    assert len(first) == 2 and len(rest) == 1
