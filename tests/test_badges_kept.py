#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/23 14:54:24.905508
Revised: 2026/12/23 15:00:46.535776

What happens to badges around the watch itself: the backfill, two saves at
once, a merged or cleaned-up title, and a deleted account.
"""

import threading

import pytest
from _badge_helpers import EVENING, notices, rows, streak_row, write_binge
from _cli_helpers import refusal
from _episode_helpers import _show
from conftest import hard_delete

from renar_backend.badge_models import UserBadge
from renar_backend.badges import backfill, hooks, store
from renar_backend.badges.catalog import BINGE
from renar_backend.catalog.title_gc import _referenced_by
from renar_backend.catalog.title_merge import merge_titles
from renar_backend.database import SessionLocal
from renar_backend.models import MediaType, Title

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


def test_the_backfill_refuses_an_unknown_account(client, capsys):
    assert backfill.main(["--user", "999999"]) == 1
    assert refusal(capsys, "badge-backfill") == "no account has the id 999999"


def test_two_saves_at_once_award_once(client, alice):
    write_binge(_show(client, alice[1])["id"], 5)
    together = threading.Barrier(2)

    def save() -> None:
        with SessionLocal() as db:
            together.wait(timeout=10)
            hooks.after_watch(db, alice[0]["id"])

    savers = [threading.Thread(target=save) for _ in range(2)]
    for saver in savers:
        saver.start()
    for saver in savers:
        saver.join(timeout=30)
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
