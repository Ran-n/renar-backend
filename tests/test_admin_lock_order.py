#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 18:52:00.000000
Revised: 2026/12/14 18:52:00.000000

Lock order: every change that can remove the last admin locks the admin rows
first (users/admin_accounts.py), then any account row. A ban or an account
deletion that locked the account row first could deadlock with a grant or a
deletion request, one waiting on the other, so the order is pinned here.
"""

import pytest

from renar_backend.moderation import account_measures
from renar_backend.users import admin_accounts

pytestmark = pytest.mark.regression


@pytest.fixture
def lock_calls(monkeypatch) -> list[str]:
    """Records, in order, each admin-rows lock and each account-row lock."""
    calls: list[str] = []
    original_admins = admin_accounts._lock_admins
    original_row = account_measures.lock_row

    def admins(db):
        calls.append("admins")
        return original_admins(db)

    def row(db, model, key):
        calls.append(f"row:{model.__name__}")
        return original_row(db, model, key)

    monkeypatch.setattr(admin_accounts, "_lock_admins", admins)
    monkeypatch.setattr(account_measures, "lock_row", row)
    return calls


def test_a_ban_locks_the_admin_rows_before_the_account(client, admin_enabled, alice, lock_calls):
    uid = alice[0]["id"]
    r = client.post(f"/admin/users/{uid}/ban", data={"reason": "spam"}, headers=admin_enabled, follow_redirects=False)

    assert r.status_code == 303
    assert lock_calls.index("admins") < lock_calls.index("row:User")


def test_a_deletion_locks_the_admin_rows_before_the_account(client, admin_enabled, alice, lock_calls):
    uid = alice[0]["id"]
    r = client.post(
        f"/admin/users/{uid}/delete", data={"reason": "illegal_content"}, headers=admin_enabled, follow_redirects=False
    )

    assert r.status_code == 303
    assert lock_calls.index("admins") < lock_calls.index("row:User")
