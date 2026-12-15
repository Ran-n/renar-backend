#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 03:01:02.841420
Revised: 2026/12/14 03:43:42.527356

An operator's rename into a released name still on its cooldown is refused,
as self-rename and signup refuse it (users/account_edit.py)."""

from datetime import timedelta

import pytest

from renar_backend.database import SessionLocal
from renar_backend.models import ModerationDecision, ReleasedUsername, User, utcnow

pytestmark = pytest.mark.regression


def _edit(client, admin, user_id, **data):
    return client.post(f"/admin/users/{user_id}/edit", data=data, headers=admin, follow_redirects=False)


def _username(user_id: int) -> str:
    with SessionLocal() as db:
        return db.get(User, user_id).username


@pytest.mark.parametrize("typed", ["gone", "GONE"])
def test_admin_rename_into_a_name_on_cooldown_is_refused(client, admin_enabled, alice, typed):
    with SessionLocal() as db:
        db.add(ReleasedUsername(username="gone", released_at=utcnow()))
        db.commit()
    r = _edit(client, admin_enabled, alice[0]["id"], username=typed, reason="harassment")
    assert r.status_code == 409
    assert _username(alice[0]["id"]) == "alice"
    with SessionLocal() as db:
        assert db.query(ModerationDecision).count() == 0


def test_admin_rename_into_a_released_name_after_its_cooldown_is_allowed(client, admin_enabled, alice):
    with SessionLocal() as db:
        db.add(ReleasedUsername(username="gone", released_at=utcnow() - timedelta(days=400)))
        db.commit()
    r = _edit(client, admin_enabled, alice[0]["id"], username="gone")
    assert r.status_code == 303
    assert _username(alice[0]["id"]) == "gone"
