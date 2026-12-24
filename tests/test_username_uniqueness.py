#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/09 15:39:03.311925
Revised: 2026/12/24 20:21:42.365319

Usernames are unique by their key (users/username_key.py): signup, the app's
rename and the panel's rename refuse a name that differs from a taken one only
by case, surrounding spaces or look-alike letters; sign-in takes any case; the
database index decides a race; rate-limit budgets are shared by every spelling.
"""

import threading
from datetime import timedelta

import pytest
from _waits import PATIENCE_S
from conftest import PASSWORD, hard_delete, login, register
from fastapi.testclient import TestClient

from renar_backend.constants import USERNAME_MIXED_SCRIPT
from renar_backend.database import SessionLocal
from renar_backend.main import app
from renar_backend.models import ReleasedUsername, User, utcnow
from renar_backend.routers import auth as auth_router
from renar_backend.users import admin_accounts, admin_login, registration, renar_import_social, security

pytestmark = pytest.mark.regression


def _signup(client, username: str, email: str):
    return client.post(
        "/auth/register",
        json={"accepts_terms": True, "username": username, "email": email, "password": PASSWORD},
    )


def _stored(user_id: int) -> User:
    with SessionLocal() as db:
        return db.get(User, user_id)


@pytest.mark.parametrize("taken", ["bob", "BOB", " bob ", "bоb", "b0b"])
def test_signup_refuses_another_spelling_of_a_taken_name(client, taken):
    register(client, "Bob")
    r = _signup(client, taken, "other@example.com")
    assert r.status_code in {409, 422}, r.text
    with SessionLocal() as db:
        assert db.query(User).count() == 1


def test_signup_trims_the_name_it_stores(client):
    r = _signup(client, "  bob  ", "bob@example.com")
    assert r.status_code == 201, r.text
    assert r.json()["username"] == "bob"
    assert _stored(r.json()["id"]).username_key == "bob"


def test_signup_refuses_a_mixed_alphabet_name(client):
    r = _signup(client, "bоb", "bob@example.com")
    assert r.status_code == 422
    assert USERNAME_MIXED_SCRIPT in r.text


def test_sign_in_takes_any_case_and_spaces(client):
    register(client, "bob")
    for typed in ("BOB", " Bob "):
        assert login(client, typed)["Authorization"].startswith("Bearer ")


def test_rename_to_another_case_of_ones_own_name_is_allowed(client, bob):
    _, headers = bob
    r = client.patch("/auth/profile", json={"username": "Bob"}, headers=headers)
    assert r.status_code == 200, r.text
    assert r.json()["username"] == "Bob"


@pytest.mark.parametrize("name", ["BOB", " bob ", "B0B"])
def test_rename_to_another_accounts_name_in_any_spelling_is_refused(client, alice, bob, name):
    _, headers = alice
    r = client.patch("/auth/profile", json={"username": name}, headers=headers)
    assert r.status_code == 409, r.text
    assert _stored(alice[0]["id"]).username == "alice"


@pytest.mark.parametrize("name", ["bоbоb", "bob​by"])
def test_rename_refuses_a_name_signup_would_refuse(client, alice, name):
    _, headers = alice
    assert client.patch("/auth/profile", json={"username": name}, headers=headers).status_code == 422
    assert _stored(alice[0]["id"]).username == "alice"


def test_a_released_name_blocks_its_other_spellings_until_the_cooldown_ends(client):
    user = register(client, "Bob")
    hard_delete(user["id"])
    assert _signup(client, "bob", "next@example.com").status_code == 409
    with SessionLocal() as db:
        db.query(ReleasedUsername).update({ReleasedUsername.released_at: utcnow() - timedelta(days=999)})
        db.commit()
    assert _signup(client, "bob", "next@example.com").status_code == 201


def test_the_index_decides_a_signup_whose_check_passed(client, monkeypatch):
    register(client, "Bob")
    monkeypatch.setattr(registration, "identity_taken", lambda *_: False)
    assert _signup(client, "bob", "other@example.com").status_code == 409


def test_the_index_decides_a_rename_whose_check_passed(client, alice, bob, monkeypatch):
    monkeypatch.setattr(registration, "name_taken", lambda *_: False)
    monkeypatch.setattr(auth_router, "username_on_cooldown", lambda *_: False)
    r = client.patch("/auth/profile", json={"username": "BOB"}, headers=alice[1])
    assert r.status_code == 409


def test_two_signups_racing_for_bob_and_BOB_create_one_account(monkeypatch):
    checked = threading.Barrier(2, timeout=PATIENCE_S)
    real = registration.identity_taken

    def both_checked(*args):
        taken = real(*args)
        checked.wait()  # each sees the name free before either inserts
        return taken

    monkeypatch.setattr(registration, "identity_taken", both_checked)
    statuses: list[int] = []

    def sign_up(name: str, email: str) -> None:
        statuses.append(_signup(TestClient(app), name, email).status_code)

    pairs = (("Bob", "first@example.com"), ("bOB", "second@example.com"))
    threads = [threading.Thread(target=sign_up, args=pair) for pair in pairs]
    for thread in threads:
        thread.start()
    for thread in threads:
        thread.join()
    assert sorted(statuses) == [201, 409]


def test_every_spelling_of_a_name_shares_one_password_budget():
    assert security._subject_key("Bob") == security._subject_key(" BOB ") == security._subject_key("bоb")
    assert security.admin_password_subject("Root") == security.admin_password_subject("root ")


def test_admin_and_import_lookups_find_any_spelling(client, admin_enabled):
    user = register(client, "Bob")
    with SessionLocal() as db:
        assert admin_accounts._user_by_name(db, " BOB ").id == user["id"]
        assert renar_import_social._account_id(db, "bob") == user["id"]
        found = admin_login.account_with_role(db, "ROOT")
        assert found is not None and found[0].username == "root"
