#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/23 14:54:24.294289
Revised: 2026/12/29 15:33:59.562208

Badges over the API: a saved watch earns them at once and only once, imported
and bulk watches never do, and who may read, mark, order and measure them.
"""

import logging
from datetime import timedelta

import pytest
from _badge_helpers import (
    EVENING,
    add_episodes,
    badge_ids,
    notices,
    rows,
    streak_row,
    write_binge,
    write_days,
    write_watch,
)
from _episode_helpers import _set_title_for_entry, _show, _watched
from _media_helpers import _create, _set_premium

from renar_backend.badge_models import UserBadge
from renar_backend.badges import hooks
from renar_backend.database import SessionLocal
from renar_backend.models import DateOrigin, User, utc_today, utcnow
from renar_backend.site_settings import get_site_settings, invalidate

pytestmark = pytest.mark.regression


def _mark(client, headers, entry_id: int, *, episode: int) -> dict:
    r = client.put(f"/media/{entry_id}/episodes/1/{episode}", json={"watched": True}, headers=headers)
    assert r.status_code == 200, r.text
    return r.json()


def _evaluate(user_id: int) -> None:
    with SessionLocal() as db:
        hooks.after_watch(db, user_id)


def _set_user(user_id: int, **fields) -> None:
    with SessionLocal() as db:
        db.query(User).filter(User.id == user_id).update(fields)
        db.commit()


def _codes(client, headers, path: str = "/badges/mine") -> list[tuple[str, int]]:
    return [(b["code"], b["tier"]) for b in client.get(path, headers=headers).json()["badges"]]


def _switch(feature: str, *, on: bool) -> None:
    with SessionLocal() as db:
        setattr(get_site_settings(db), f"premium_{feature}_enabled", on)
        db.commit()
    invalidate()


# ---------- earning ----------


def test_marking_five_new_episodes_earns_on_air_binge_and_premiere(client, alice):
    user_id, headers = alice[0]["id"], alice[1]
    entry = _show(client, headers, total_episodes=6)["id"]
    title_id = add_episodes(entry, *[utc_today()] * 6)
    for n in range(1, 5):
        _mark(client, headers, entry, episode=n)
    assert rows(user_id) == {("premiere_night", 1)}
    _mark(client, headers, entry, episode=5)
    assert rows(user_id) == {("premiere_night", 1), ("on_air", 1), ("binge", 1)}
    _mark(client, headers, entry, episode=6)
    assert len(notices(user_id)) == 3, "nothing is told twice"
    assert ("Badge earned: On air", "Dark · Bronze") in notices(user_id)
    shelf = client.get("/badges/mine", headers=headers).json()
    assert shelf["streak"] == {"current": 1, "longest": 1}
    on_air = next(b for b in shelf["badges"] if b["code"] == "on_air")
    assert (on_air["title"], on_air["count"], on_air["seen"]) == ({"id": title_id, "title": "Dark"}, 5, False)


def test_a_season_marked_at_once_earns_nothing(client, alice):
    user_id, headers = alice[0]["id"], alice[1]
    entry = _show(client, headers, total_episodes=5)["id"]
    add_episodes(entry, *[utc_today()] * 5)
    body = {"season": 1, "episodes": [1, 2, 3, 4, 5], "watched": True}
    assert client.post(f"/media/{entry}/episodes/bulk", json=body, headers=headers).status_code == 200
    assert rows(user_id) == set()
    assert streak_row(user_id) is None


@pytest.mark.parametrize("origin", [o for o in DateOrigin if o != DateOrigin.marked])
def test_only_tapped_watches_count(client, alice, origin):
    user_id, headers = alice[0]["id"], alice[1]
    entry = _show(client, headers)["id"]
    for n in range(1, 6):
        write_watch(entry, n, EVENING, origin=origin)
    _evaluate(user_id)
    assert rows(user_id) == set()


def test_a_finale_needs_the_show_to_have_ended(client, alice):
    user_id, headers = alice[0]["id"], alice[1]
    entry = _show(client, headers)["id"]
    add_episodes(entry, EVENING.date() - timedelta(days=7), EVENING.date(), None)
    write_watch(entry, 2, EVENING)
    _set_title_for_entry(client, headers, entry, show_status="Returning Series")
    _evaluate(user_id)
    assert rows(user_id) == set()
    _set_title_for_entry(client, headers, entry, show_status="Ended")
    _evaluate(user_id)
    assert rows(user_id) == {("finale", 1)}


def test_a_film_keeps_the_streak_when_added_finished_or_watched_again(client, alice):
    user_id, headers = alice[0]["id"], alice[1]
    film = _create(client, headers, status="want_to_watch")["id"]
    assert streak_row(user_id) is None
    client.patch(f"/media/{film}", json={"favorite": True}, headers=headers)
    assert streak_row(user_id) is None
    client.patch(f"/media/{film}", json={"status": "completed"}, headers=headers)
    assert streak_row(user_id) == (utc_today(), 1, 1)
    assert client.post(f"/media/{film}/rewatch", json={}, headers=headers).status_code == 200
    assert streak_row(user_id) == (utc_today(), 1, 1)


def test_unmarking_ends_the_run_but_not_the_longest_nor_the_badge(client, alice):
    user_id, headers = alice[0]["id"], alice[1]
    entry = _show(client, headers, total_episodes=9)["id"]
    write_days(entry, utcnow() - timedelta(days=6), 7)
    _evaluate(user_id)
    assert rows(user_id) == {("daily_streak", 7)}
    assert notices(user_id) == [("Badge earned: Daily streak", "7 days in a row")]
    for n in range(1, 8):
        client.put(f"/media/{entry}/episodes/1/{n}", json={"watched": False}, headers=headers)
    assert client.get("/badges/mine", headers=headers).json()["streak"] == {"current": 0, "longest": 7}
    assert rows(user_id) == {("daily_streak", 7)}


def _delete_entry(client, headers, film: int) -> None:
    assert client.delete(f"/media/{film}", headers=headers).status_code == 204


def _date_the_film(client, headers, film: int) -> None:
    r = client.patch(f"/media/{film}/watch-date", json={"watched_at": EVENING.isoformat()}, headers=headers)
    assert r.status_code == 200, r.text


def _date_its_event(client, headers, film: int) -> None:
    event = client.get(f"/media/{film}/rewatch-events", headers=headers).json()[0]["id"]
    body = {"watched_at": EVENING.isoformat()}
    r = client.patch(f"/media/{film}/rewatch-events/{event}/date", json=body, headers=headers)
    assert r.status_code == 200, r.text


def _delete_its_event(client, headers, film: int) -> None:
    event = client.get(f"/media/{film}/rewatch-events", headers=headers).json()[0]["id"]
    assert client.delete(f"/media/{film}/rewatch-events/{event}", headers=headers).status_code == 200


@pytest.mark.parametrize("change", [_delete_entry, _date_the_film, _date_its_event, _delete_its_event])
def test_taking_the_only_watch_away_ends_the_run(client, alice, change):
    headers = alice[1]
    film = _create(client, headers, status="completed")["id"]
    assert client.get("/badges/mine", headers=headers).json()["streak"]["current"] == 1
    change(client, headers, film)
    assert client.get("/badges/mine", headers=headers).json()["streak"] == {"current": 0, "longest": 1}


def test_an_undone_rewatch_ends_the_run_it_made(client, alice):
    headers = alice[1]
    film = _create(client, headers, status="completed")["id"]
    _date_the_film(client, headers, film)
    assert client.post(f"/media/{film}/rewatch", json={}, headers=headers).status_code == 200
    assert client.get("/badges/mine", headers=headers).json()["streak"]["current"] == 1
    assert client.request("DELETE", f"/media/{film}/rewatch", json={}, headers=headers).status_code == 200
    assert client.get("/badges/mine", headers=headers).json()["streak"]["current"] == 0


def test_a_broken_rule_is_logged_and_the_watch_is_kept(client, alice, monkeypatch, caplog):
    def broken(db, user_id):
        raise RuntimeError("boom")

    monkeypatch.setattr(hooks, "EVALUATORS", (broken,))
    entry = _show(client, alice[1])["id"]
    with caplog.at_level(logging.ERROR, logger="renar_backend.badges"):
        _mark(client, alice[1], entry, episode=1)
    assert _watched(client, alice[1], entry) == [(1, 1)]
    assert any(r.name == "renar_backend.badges" and r.exc_info for r in caplog.records)


def test_an_account_gone_meanwhile_earns_nothing(client):
    _evaluate(999_999)
    assert rows(999_999) == set()


# ---------- cards ----------


def test_the_cards_are_silver_and_up_and_each_shows_once(client, alice, bob):
    user_id, headers = alice[0]["id"], alice[1]
    write_binge(_show(client, headers, total_episodes=10)["id"], 10, utcnow() - timedelta(hours=1))
    _evaluate(user_id)
    waiting = client.get("/badges/unseen", headers=headers).json()
    assert [(b["code"], b["tier"]) for b in waiting] == [("binge", 2)]

    ids = [b["id"] for b in waiting]
    assert client.post("/badges/seen", json={"ids": ids}, headers=bob[1]).json() == {"marked": 0, "ignored": 1}
    assert client.get("/badges/unseen", headers=headers).json() == waiting
    assert client.post("/badges/seen", json={"ids": ids}, headers=headers).json() == {"marked": 1, "ignored": 0}
    assert client.get("/badges/unseen", headers=headers).json() == []


# ---------- reading ----------


def test_the_catalog_needs_no_account(client):
    catalog = {b["code"]: b for b in client.get("/badges/catalog").json()}
    assert catalog["binge"] == {"code": "binge", "subject": "title", "thresholds": [5, 10, 20], "days": []}
    assert catalog["daily_streak"]["thresholds"] == [7, 30, 100]


def test_a_profile_shows_its_badges_to_whoever_may_see_it(client, alice, bob):
    write_binge(_show(client, alice[1])["id"], 5)
    _evaluate(alice[0]["id"])
    path = f"/users/{alice[0]['id']}/badges"
    shelf = client.get(path, headers=bob[1]).json()
    assert [b["code"] for b in shelf["badges"]] == ["binge"]
    assert "seen" not in shelf["badges"][0]
    assert shelf["streak"] == {"current": 0, "longest": 1}

    client.post(f"/users/{bob[0]['id']}/block", headers=alice[1])
    assert client.get(path, headers=bob[1]).status_code == 404
    client.delete(f"/users/{bob[0]['id']}/block", headers=alice[1])
    _set_user(alice[0]["id"], banned=True)
    assert client.get(path, headers=bob[1]).status_code == 410


def test_a_badge_this_version_does_not_know_is_left_out(client, alice):
    with SessionLocal() as db:
        db.add(UserBadge(user_id=alice[0]["id"], badge_code="from_later", tier=1, earned_at=utcnow()))
        db.commit()
    assert _codes(client, alice[1]) == []


# ---------- premium ----------


@pytest.mark.parametrize("feature", ["badge_progress", "badge_showcase"])
def test_the_extras_are_premium_and_can_be_switched_off(client, alice, feature):
    def ask():
        if feature == "badge_progress":
            return client.get("/badges/progress", headers=alice[1]).status_code
        return client.put("/badges/showcase", json={"badge_ids": []}, headers=alice[1]).status_code

    assert ask() == 403
    _set_premium(alice[0]["id"])
    assert ask() == 200
    _switch(feature, on=False)
    assert ask() == 403


def test_progress_aims_at_the_next_tier(client, alice):
    user_id, headers = alice[0]["id"], alice[1]
    _set_premium(user_id)
    small, big, last = (_show(client, headers, title=name)["id"] for name in ("Small", "Big", "Last"))
    write_watch(small, 1, EVENING - timedelta(days=9))
    write_binge(big, 20)
    write_watch(last, 1, EVENING - timedelta(days=8))  # a smaller count after the best one changes nothing
    _evaluate(user_id)
    rows_by_code = {p["code"]: p for p in client.get("/badges/progress", headers=headers).json()}
    binge = rows_by_code["binge"]
    assert (binge["count"], binge["next_threshold"], binge["title"]["title"]) == (20, None, "Big")
    finale = {"code": "finale", "count": 0, "next_threshold": 1, "next_days": None, "title": None}
    assert rows_by_code["finale"] == finale
    assert rows_by_code["on_air"]["title"] is None
    streak = rows_by_code["daily_streak"]
    assert (streak["count"], streak["next_threshold"]) == (0, 7)


def test_the_showcase_comes_first_while_premium(client, alice, bob):
    user_id, headers = alice[0]["id"], alice[1]
    _set_premium(user_id)
    write_binge(_show(client, headers)["id"], 10)
    _evaluate(user_id)
    newest_first = _codes(client, headers)
    assert newest_first == [("binge", 2), ("binge", 1)]
    bronze, silver = badge_ids(user_id)

    def choose(*ids: int):
        return client.put("/badges/showcase", json={"badge_ids": list(ids)}, headers=headers)

    assert [b["id"] for b in choose(bronze, silver).json()["badges"]] == [bronze, silver]
    assert _codes(client, bob[1], f"/users/{user_id}/badges") == [("binge", 1), ("binge", 2)]
    assert choose(bronze).status_code == 200, "a new choice replaces the old one"
    assert choose(bronze, bronze).status_code == 422
    assert choose(bronze, 999_999).status_code == 422
    assert choose(*range(1, 8)).status_code == 422, "six at most"

    _set_premium(user_id, days=-1)
    assert _codes(client, headers) == newest_first, "kept, but not applied"
    _set_premium(user_id)
    assert _codes(client, headers) == newest_first[::-1]
    assert choose().status_code == 200
    assert _codes(client, headers) == newest_first
