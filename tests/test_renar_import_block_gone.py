#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 18:26:04.609211
Revised: 2026/12/23 13:26:09.539758

A block in a Renar export whose account is deleted while the import runs
(block_user raises TargetGone) is dropped and counted, instead of failing the
whole import (users/renar_import_social.py).
"""

from collections import Counter

import pytest

from renar_backend.database import SessionLocal
from renar_backend.social.errors import TargetGone
from renar_backend.users import renar_import_social
from renar_backend.users.renar_import_run import ImportRun

pytestmark = pytest.mark.regression


def test_a_block_whose_account_vanishes_mid_import_is_dropped(alice, bob, monkeypatch):
    alice_user, _ = alice
    bob_user, _ = bob

    def gone(db, blocker_id, blocked_id, *, made_at):
        raise TargetGone(f"user {blocked_id} was deleted")

    monkeypatch.setattr(renar_import_social, "block_user", gone)
    dropped: list[Counter] = []
    monkeypatch.setattr(renar_import_social, "log_dropped", lambda user_id, what, counts: dropped.append(counts))
    run = ImportRun(user_id=alice_user["id"], summary=Counter(), report=lambda **_: None, rewatches_left=0)
    with SessionLocal() as db:
        renar_import_social._import_blocks(db, run, {"blocked_users": [{"username": bob_user["username"]}]})
    assert run.summary["blocks"] == 0
    assert sum(dropped[0].values()) == 1
