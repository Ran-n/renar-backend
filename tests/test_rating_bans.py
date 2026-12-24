#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/09 12:00:00.000000
Revised: 2026/12/24 20:21:41.918874

Banned accounts leave ratings out of every average and count (film ratings,
episode ratings, the show's episode list): the rating triggers skip a banned
owner, a ban or unban moves that user's contributions in the same transaction,
and deleting a user never removes a contribution twice.
"""

import threading
import time

import pytest
from _catalog_helpers import catalog_title_id
from _waits import PATIENCE_S
from conftest import hard_delete
from sqlalchemy import text
from sqlalchemy.exc import OperationalError

from renar_backend.database import SessionLocal
from renar_backend.models import LibraryEntry, User


def _film() -> dict:
    return {"media_type": "film", "title_id": catalog_title_id("film", 949, "Heat")}


def _show() -> dict:
    return {"title_id": catalog_title_id("tv_show", 70523, "Dark"), "season": 1, "episode": 1}


@pytest.fixture
def carol(make_user):
    return make_user("carol")


def _set_banned(user_id: int, banned: bool) -> None:
    with SessionLocal() as db:
        db.get(User, user_id).banned = banned
        db.commit()


def _film_rating(client, headers) -> dict:
    return client.get(
        "/media/ratings", params={"media_type": "film", "title_id": catalog_title_id("film", 949)}, headers=headers
    ).json()


def _episode_rating(client, headers) -> dict:
    return client.get("/media/episode-ratings", params=_show(), headers=headers).json()


def _rate_film(client, headers, rating: int) -> None:
    r = client.post("/media", json={**_film(), "rating": rating}, headers=headers)
    assert r.status_code == 201, r.text


def _rate_episode(client, headers, rating: int) -> None:
    show = client.post(
        "/media",
        json={"media_type": "tv_show", "title_id": catalog_title_id("tv_show", 70523, "Dark"), "total_episodes": 3},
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


def _sql(statement: str, **params) -> None:
    with SessionLocal() as db:
        db.execute(text(statement), params)
        db.commit()


def test_a_rating_edited_or_deleted_while_banned_is_counted_correctly_on_unban(client, alice, bob):
    """Ban, edit, unban, ban; and a delete while banned. The totals always equal the
    contributions of the accounts that aren't banned at that moment."""
    bob_user, bob_headers = bob
    _, alice_headers = alice
    _rate_film(client, alice_headers, 80)
    _rate_film(client, bob_headers, 60)

    _set_banned(bob_user["id"], True)
    _sql("UPDATE media_items SET rating = 30 WHERE user_id = :u", u=bob_user["id"])
    assert _film_rating(client, alice_headers) == {"average": 80, "count": 1}
    _set_banned(bob_user["id"], False)
    assert _film_rating(client, alice_headers) == {"average": 55, "count": 2}
    _set_banned(bob_user["id"], True)
    assert _film_rating(client, alice_headers) == {"average": 80, "count": 1}

    with SessionLocal() as db:  # the ORM path, as the app deletes: children go first
        for entry in db.query(LibraryEntry).filter(LibraryEntry.user_id == bob_user["id"]).all():
            db.delete(entry)
        db.commit()
    assert _film_rating(client, alice_headers) == {"average": 80, "count": 1}
    _set_banned(bob_user["id"], False)
    assert _film_rating(client, alice_headers) == {"average": 80, "count": 1}


def test_a_null_rating_moves_nothing_through_a_ban(client, alice, bob):
    bob_user, bob_headers = bob
    _, alice_headers = alice
    _rate_film(client, alice_headers, 80)
    r = client.post("/media", json=_film(), headers=bob_headers)  # no rating
    assert r.status_code == 201, r.text
    _set_banned(bob_user["id"], True)
    assert _film_rating(client, alice_headers) == {"average": 80, "count": 1}
    _set_banned(bob_user["id"], False)
    assert _film_rating(client, alice_headers) == {"average": 80, "count": 1}


def _start_ban(user_id: int, errors: list) -> threading.Thread:
    """Ban `user_id` from its own session on a thread; failures go to `errors`."""

    def ban() -> None:
        banner = SessionLocal()
        try:
            banner.get(User, user_id).banned = True
            banner.commit()
        except BaseException as exc:  # collected and asserted by the test, never swallowed
            errors.append(exc)
        finally:
            banner.close()

    worker = threading.Thread(target=ban)
    worker.start()
    return worker


def test_a_rating_written_while_a_ban_is_in_flight_is_counted_exactly_once(client, alice, bob):
    """Race: a rating insert holds its transaction open while another session bans
    its owner. The owner row lock (FOR NO KEY UPDATE in the rating trigger) makes the ban
    wait for the rating; the ban then removes the committed rating, once."""
    bob_user, _bob_headers = bob
    _, alice_headers = alice
    _rate_film(client, alice_headers, 80)
    with SessionLocal() as db:
        title_id = db.query(LibraryEntry.title_id).filter(LibraryEntry.user_id == alice[0]["id"]).scalar()

    errors: list[BaseException] = []
    rater = SessionLocal()
    try:
        rater.add(LibraryEntry(user_id=bob_user["id"], title_id=title_id, status="completed", rating=60))
        rater.flush()  # the rating trigger has now locked bob's user row, in-flight
        worker = _start_ban(bob_user["id"], errors)
        time.sleep(0.5)
        assert worker.is_alive(), "the ban should wait for the in-flight rating write"
        rater.commit()
        worker.join(PATIENCE_S)
        assert not worker.is_alive()
    finally:
        rater.rollback()
        rater.close()
    assert errors == []
    assert _film_rating(client, alice_headers) == {"average": 80, "count": 1}
    _set_banned(bob_user["id"], False)
    assert _film_rating(client, alice_headers) == {"average": 70, "count": 2}


def test_the_owner_check_holds_the_owner_row_until_its_transaction_ends(bob):
    """The race's mechanism, on its own: the owner check locks the owner's row
    (FOR NO KEY UPDATE), so a ban's UPDATE of that row waits until the check's transaction
    ends. Without the lock the ban would run past a rating write in flight."""
    bob_user, _ = bob
    checker = SessionLocal()
    errors: list[BaseException] = []
    try:
        checker.execute(text("SELECT _rating_owner_counts(:u)"), {"u": bob_user["id"]})
        worker = _start_ban(bob_user["id"], errors)
        time.sleep(0.5)
        assert worker.is_alive(), "the ban must wait for the owner check's lock"
        checker.commit()
        worker.join(PATIENCE_S)
        assert not worker.is_alive()
    finally:
        checker.rollback()
        checker.close()
    assert errors == []
    with SessionLocal() as db:
        assert db.get(User, bob_user["id"]).banned is True


def test_two_owner_checks_for_one_user_never_share_the_lock(bob):
    """Regression: the owner check locked FOR SHARE. A media_items insert runs it
    before the watch-minutes trigger updates the same users row, so two inserts
    for one user both held the shared lock and deadlocked on the upgrade. The
    check now takes FOR NO KEY UPDATE: a second check waits for the first."""
    bob_id = bob[0]["id"]
    first = SessionLocal()
    second = SessionLocal()
    try:
        first.execute(text("SELECT _rating_owner_counts(:u)"), {"u": bob_id})
        second.execute(text("SET LOCAL lock_timeout = '500ms'"))
        with pytest.raises(OperationalError):
            second.execute(text("SELECT _rating_owner_counts(:u)"), {"u": bob_id})
    finally:
        second.rollback()
        second.close()
        first.rollback()
        first.close()
