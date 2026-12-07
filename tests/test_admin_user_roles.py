#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/07 14:32:18.606764
Revised: 2026/12/07 15:39:20.403422

The Users pages show which accounts have a panel role: an ``admin`` or
``moderator`` pill beside the username in the list and on the account's
page, and nothing for an account without one (routers/admin/_user_roles.py).
"""

import pytest

from renar_backend.database import SessionLocal
from renar_backend.models import AdminRole
from renar_backend.routers.admin._user_roles import role_pill, roles_of
from renar_backend.users import admin_accounts

pytestmark = pytest.mark.regression

ADMIN_PILL = '<span class="pill role-pill role-admin" title="panel role: admin">admin</span>'
MOD_PILL = '<span class="pill role-pill role-moderator" title="panel role: moderator">moderator</span>'


def _grant(username: str, role: AdminRole) -> None:
    with SessionLocal() as db:
        admin_accounts.grant(db, username, role)


def test_the_list_marks_admins_and_moderators_only(client, admin_enabled, alice, bob):
    _grant("alice", AdminRole.moderator)
    page = client.get("/admin/users", headers=admin_enabled).text
    rows = {name: row for row in page.split("<tr>") for name in ("root", "alice", "bob") if f">{name}</a>" in row}
    assert ADMIN_PILL in rows["root"]
    assert MOD_PILL in rows["alice"]
    assert 'class="pill role-pill' not in rows["bob"]


def test_an_accounts_page_shows_its_role(client, admin_enabled, alice, bob):
    _grant("alice", AdminRole.admin)
    alice_id, bob_id = alice[0]["id"], bob[0]["id"]
    assert ADMIN_PILL in client.get(f"/admin/users/{alice_id}", headers=admin_enabled).text
    assert 'class="pill role-pill' not in client.get(f"/admin/users/{bob_id}", headers=admin_enabled).text


def test_roles_of_answers_only_the_asked_ids(alice, bob):
    _grant("alice", AdminRole.admin)
    with SessionLocal() as db:
        assert roles_of(db, []) == {}
        assert roles_of(db, [alice[0]["id"], bob[0]["id"]]) == {alice[0]["id"]: "admin"}


def test_role_pill_is_empty_without_a_role():
    assert role_pill(None) == ""
    assert role_pill("") == ""
