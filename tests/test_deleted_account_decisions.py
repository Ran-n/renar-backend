#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/15 08:07:04.297842
Revised: 2026/12/15 08:07:04.297842

A suspension or withdrawn review rights end when the account is deleted, so the
decision's 6-month retention starts and the purge removes it in time; before,
the deletion nulled its user_id first and the measure stayed open for good.
"""

from datetime import timedelta

import pytest
from conftest import hard_delete
from test_moderation_decisions import _decisions, _post

from renar_backend.database import SessionLocal
from renar_backend.models import ModerationAction, ReviewWhitelist, utcnow
from renar_backend.moderation.decisions import RETENTION_DAYS, purge_expired_decisions

pytestmark = pytest.mark.regression


def test_a_banned_account_deleted_ends_its_suspension_and_is_purged_in_time(client, admin_enabled, alice):
    alice_user, _ = alice
    assert _post(client, admin_enabled, f"/users/{alice_user['id']}/ban", reason="spam").status_code == 303
    hard_delete(alice_user["id"])
    [d] = _decisions()
    assert d.action is ModerationAction.account_suspended and d.user_id is None
    assert d.measure_ended_at is not None
    with SessionLocal() as db:
        assert purge_expired_decisions(db, utcnow() + timedelta(days=RETENTION_DAYS + 1)) == 1


def test_an_account_without_review_rights_deleted_ends_that_measure(client, admin_enabled, alice):
    alice_user, _ = alice
    with SessionLocal() as db:
        db.add(ReviewWhitelist(user_id=alice_user["id"]))
        db.commit()
    path = f"/users/{alice_user['id']}/unwhitelist-review"
    assert _post(client, admin_enabled, path, reason="spam").status_code == 303
    hard_delete(alice_user["id"])
    [d] = _decisions()
    assert d.action is ModerationAction.review_rights_withdrawn and d.measure_ended_at is not None
