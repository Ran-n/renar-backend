#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/23 14:54:24.905508
Revised: 2026/12/24 20:21:41.473546

What happens to badges around the watch itself: the backfill, two saves at
once, a merged or cleaned-up title, and a deleted account.
"""

import threading
from datetime import UTC, datetime, timedelta

import pytest
from _badge_helpers import EVENING, add_episodes, notices, rows, streak_row, write_binge, write_watch
from _cli_helpers import refusal
from _episode_helpers import _show
from _waits import PATIENCE_S
from conftest import hard_delete

from renar_backend.badge_models import UserBadge
from renar_backend.badges import backfill, hooks, store
from renar_backend.badges.catalog import BINGE
from renar_backend.catalog.title_gc import _referenced_by
from renar_backend.catalog.title_merge import merge_titles
from renar_backend.database import SessionLocal
from renar_backend.models import MediaType, Title, WatchEvent, utcnow

pytestmark = pytest.mark.regression


def _title(db, name: str) -> Title:
    title = Title(media_type=MediaType.tv_show, title=name, title_key=name.lower())
    db.add(title)
    db.flush()
    return title


def _give(db, user_id: int, title_id: int, *, tier: int) -> None:
    db.add(UserBadge(user_id=user_id, badge_code="binge", title_id=title_id, tier=tier, earned_at=EVENING))
    db.flush()


def test_the_backfill_gives_what_a_save_would_silently_and_once(client, alice, bob, capsys):
    for user in (alice, bob):
        write_binge(_show(client, user[1])["id"], 10)
    with SessionLocal() as db:
        hooks.after_watch(db, bob[0]["id"])
    assert backfill.main([]) == 0
    assert "binge: 2" in capsys.readouterr().out
    assert rows(alice[0]["id"]) == rows(bob[0]["id"]) == {("binge", 1), ("binge", 2)}
    assert notices(alice[0]["id"]) == []
    assert client.get("/badges/unseen", headers=alice[1]).json() == [], "no card for the past"
    assert backfill.main(["--user", str(alice[0]["id"])]) == 0
    assert "No new badges." in capsys.readouterr().out


def test_a_watch_before_the_backfill_is_not_told_about_the_past(client, alice):
    user_id, headers = alice[0]["id"], alice[1]
    write_binge(_show(client, headers)["id"], 10)
    show = _show(client, headers, title="New", total_episodes=5)["id"]
    write_binge(show, 4, utcnow() - timedelta(hours=1))
    add_episodes(show, *[EVENING.date()] * 5)
    r = client.put(f"/media/{show}/episodes/1/5", json={"watched": True}, headers=headers)
    assert r.status_code == 200, r.text
    assert rows(user_id) == {("binge", 1), ("binge", 2)}
    assert notices(user_id) == [("Badge earned: Binge", "New · Bronze")]


def test_an_account_that_fails_does_not_stop_the_backfill(client, alice, bob, monkeypatch, capsys):
    write_binge(_show(client, bob[1])["id"], 5)
    evaluate = backfill.evaluate

    def broken_for_alice(db, user_id, **how):
        if user_id == alice[0]["id"]:
            raise RuntimeError("boom")
        return evaluate(db, user_id, **how)

    monkeypatch.setattr(backfill, "evaluate", broken_for_alice)
    assert backfill.main([]) == 1
    assert refusal(capsys, "badge-backfill").startswith(f"1 of 2 accounts failed (ids {alice[0]['id']})")
    assert rows(bob[0]["id"]) == {("binge", 1)}


@pytest.mark.parametrize(
    "when", [datetime(9999, 12, 31, 23, 59, tzinfo=UTC), datetime(1, 1, 1, tzinfo=UTC), EVENING.replace(year=2100)]
)
def test_a_tap_with_an_impossible_date_is_left_out(client, alice, when):
    user_id, headers = alice[0]["id"], alice[1]
    entry = _show(client, headers)["id"]
    write_watch(entry, 1, EVENING)
    write_watch(entry, 2, when)
    with SessionLocal() as db:
        db.query(WatchEvent).update({"utc_offset_minutes": 840 if when.year > 1 else -840})
        db.commit()
        hooks.evaluate(db, user_id)
    assert streak_row(user_id)[1:] == (1, 1)


def test_the_backfill_refuses_an_unknown_account(client, capsys):
    assert backfill.main(["--user", "999999"]) == 1
    assert refusal(capsys, "badge-backfill") == "no account has the id 999999"


def test_two_saves_at_once_award_once(client, alice):
    write_binge(_show(client, alice[1])["id"], 5, utcnow() - timedelta(hours=1))
    together = threading.Barrier(2)

    def save() -> None:
        with SessionLocal() as db:
            together.wait(timeout=PATIENCE_S)
            hooks.after_watch(db, alice[0]["id"])

    savers = [threading.Thread(target=save) for _ in range(2)]
    for saver in savers:
        saver.start()
    for saver in savers:
        saver.join(timeout=PATIENCE_S)
    assert rows(alice[0]["id"]) == {("binge", 1)}
    assert len(notices(alice[0]["id"])) == 1


def test_a_tier_someone_else_wrote_first_is_not_told_again(client, alice):
    with SessionLocal() as db:
        title = _title(db, "Dark")
        _give(db, alice[0]["id"], title.id, tier=1)
        user = hooks.User(id=alice[0]["id"], language="en")
        assert store.award(db, user, store.Award(BINGE, title.id, 1, EVENING)) is False
        db.commit()
    assert notices(alice[0]["id"]) == []


def test_a_merge_moves_badges_and_keeps_one_of_each_tier(client, alice):
    with SessionLocal() as db:
        loser, winner = _title(db, "Dark"), _title(db, "Dark (2017)")
        for title_id, tier in ((loser.id, 1), (loser.id, 2), (winner.id, 1)):
            _give(db, alice[0]["id"], title_id, tier=tier)
        merge_titles(db, loser=loser, winner=winner)
        db.commit()
        kept = {(b.title_id, b.tier) for b in db.query(UserBadge)}
        assert kept == {(winner.id, 1), (winner.id, 2)}


def test_a_title_a_badge_names_is_not_cleaned_up(client, alice):
    with SessionLocal() as db:
        named, unnamed = _title(db, "Dark"), _title(db, "Nobody")
        _give(db, alice[0]["id"], named.id, tier=1)
        kept = {t for (t,) in db.query(Title.id).filter(_referenced_by(Title.id))}
        assert named.id in kept
        assert unnamed.id not in kept


def test_deleting_an_account_takes_its_badges(client, alice):
    write_binge(_show(client, alice[1])["id"], 5)
    with SessionLocal() as db:
        hooks.after_watch(db, alice[0]["id"])
    hard_delete(alice[0]["id"])
    assert rows(alice[0]["id"]) == set()
    assert streak_row(alice[0]["id"]) is None
