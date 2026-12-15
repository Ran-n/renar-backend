#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/15 02:40:49.654922
Revised: 2026/12/15 07:26:08.105818

A follow that the user makes in the app while a Renar import runs is kept and
counted as an existing follow; it does not fail the whole import on
uq_follow_pair (users/renar_import_social.py).
"""

from collections import Counter

import pytest
from conftest import hard_delete
from test_moderation_decisions import carol as _carol_fixture

from renar_backend.database import SessionLocal
from renar_backend.models import Follow, UserBlock
from renar_backend.users import renar_import_social
from renar_backend.users.renar_import_run import ImportRun

pytestmark = pytest.mark.regression

carol = _carol_fixture  # a third account


def test_a_follow_made_in_the_app_during_the_import_is_counted_as_existing(alice, bob, monkeypatch):
    alice_user, _ = alice
    bob_user, _ = bob
    real_account_id = renar_import_social._account_id

    def follow_in_the_app_then_resolve(db, username):
        target = real_account_id(db, username)
        with SessionLocal() as other:  # the user follows the same account from the app mid-import
            other.add(Follow(follower_id=alice_user["id"], followed_id=target))
            other.commit()
        return target

    monkeypatch.setattr(renar_import_social, "_account_id", follow_in_the_app_then_resolve)
    run = ImportRun(user_id=alice_user["id"], summary=Counter(), report=lambda **_: None, rewatches_left=0)
    with SessionLocal() as db:
        renar_import_social._import_follows(db, run, [bob_user["username"]])

    assert run.summary["follows"] == 0
    assert run.summary["follows_skipped"] == 1
    with SessionLocal() as db:
        assert db.query(Follow).filter_by(follower_id=alice_user["id"], followed_id=bob_user["id"]).count() == 1


def test_a_follow_the_export_names_is_restored_and_counted_as_a_follow(alice, bob):
    alice_user, _ = alice
    bob_user, _ = bob
    run = ImportRun(user_id=alice_user["id"], summary=Counter(), report=lambda **_: None, rewatches_left=0)
    with SessionLocal() as db:
        renar_import_social._import_follows(db, run, [bob_user["username"]])

    assert run.summary["follows"] == 1
    assert run.summary["follows_skipped"] == 0
    with SessionLocal() as db:
        assert db.query(Follow).filter_by(follower_id=alice_user["id"], followed_id=bob_user["id"]).count() == 1


def _run_follows(alice_user: dict, usernames: list[str]) -> Counter:
    run = ImportRun(user_id=alice_user["id"], summary=Counter(), report=lambda **_: None, rewatches_left=0)
    with SessionLocal() as db:
        renar_import_social._import_follows(db, run, usernames)
    return run.summary


def test_a_block_made_in_the_app_during_the_import_is_not_undone_by_a_follow(alice, bob, monkeypatch):
    """Regression: the blocks were read once at the start, so a block made meanwhile was followed across."""
    alice_user, _ = alice
    bob_user, _ = bob
    real_account_id = renar_import_social._account_id

    def block_in_the_app_then_resolve(db, username):
        target = real_account_id(db, username)
        with SessionLocal() as other:
            other.add(UserBlock(blocker_id=target, blocked_id=alice_user["id"]))
            other.commit()
        return target

    monkeypatch.setattr(renar_import_social, "_account_id", block_in_the_app_then_resolve)
    summary = _run_follows(alice_user, [bob_user["username"]])
    assert (summary["follows"], summary["follows_skipped"]) == (0, 1)
    with SessionLocal() as db:
        assert db.query(Follow).count() == 0


def test_an_account_deleted_during_the_import_is_skipped_and_the_rest_follow(alice, bob, carol, monkeypatch):
    """Regression: the follow's foreign key failed the whole import."""
    alice_user, _ = alice
    bob_user, _ = bob
    carol_user, _ = carol
    real_account_id = renar_import_social._account_id

    def delete_bob_then_resolve(db, username):
        target = real_account_id(db, username)
        if target == bob_user["id"]:
            hard_delete(target)
        return target

    monkeypatch.setattr(renar_import_social, "_account_id", delete_bob_then_resolve)
    summary = _run_follows(alice_user, [bob_user["username"], carol_user["username"]])
    assert (summary["follows"], summary["follows_skipped"]) == (1, 1)
    with SessionLocal() as db:
        assert [f.followed_id for f in db.query(Follow)] == [carol_user["id"]]
