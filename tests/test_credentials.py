#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/25 10:12:07.289705
Revised: 2026/12/14 04:33:16.939144

users/credentials.py: which account a username-or-email opens, that an
unknown one costs the same as a wrong password, and that every credential
endpoint draws on one brute-force budget per account.
"""

import time
from types import SimpleNamespace

import pytest
from conftest import PASSWORD, login, register

from renar_backend import site_settings
from renar_backend.config import settings
from renar_backend.database import SessionLocal, engine
from renar_backend.models import User
from renar_backend.routers import auth as auth_router
from renar_backend.users import credentials, security

NEW_PASSWORD = "new-password-1"


def _login(client, username: str, password: str = PASSWORD):
    return client.post("/auth/login", data={"username": username, "password": password})


def _set(user_id: int, **attrs) -> None:
    with SessionLocal() as db:
        user = db.get(User, user_id)
        for name, value in attrs.items():
            setattr(user, name, value)
        db.commit()


@pytest.fixture
def guard_on(monkeypatch):
    monkeypatch.setattr(settings, "abuse_guard_enabled", True)
    monkeypatch.setattr(settings, "login_backoff_threshold", 3)
    security._login_failures_by_key.clear()
    security._login_failures_by_account.clear()
    yield
    security._login_failures_by_key.clear()
    security._login_failures_by_account.clear()


def test_an_address_opens_its_own_account_not_the_one_named_after_it(client):
    squatter, victim = register(client, "squatter"), register(client, "victim")
    _set(squatter["id"], username="victim@example.com", password_hash=credentials.hash_password("other-password"))
    with SessionLocal() as db:
        assert credentials.find_account("victim@example.com", db).id == victim["id"]
    assert _login(client, "victim@example.com").status_code == 200


def test_older_username_with_an_at_sign_still_signs_in(client):
    user = register(client, "oldtimer")
    _set(user["id"], username="old@timer")
    assert _login(client, "old@timer").status_code == 200


@pytest.mark.parametrize("typed", ["  Alice@Example.COM  ", "\talice@example.com\n", "\u00a0alice@example.com\u00a0"])
def test_an_address_typed_with_any_whitespace_is_stored_in_the_form_the_database_checks(client, alice, typed):
    """normalize_email strips every whitespace character, a superset of the
    database check (lower(btrim(email)), spaces only). The stored form satisfies
    that check, and the typed form still signs in."""
    stored = credentials.normalize_email(typed)
    assert stored == stored.strip(" ").lower()
    _set(alice[0]["id"], email=stored)
    assert _login(client, typed).status_code == 200


def test_address_signs_in_whatever_its_capitals(client, alice):
    assert _login(client, "Alice@Example.COM").status_code == 200


def test_nul_byte_is_an_ordinary_wrong_credential(client):
    assert _login(client, "a\x00b").status_code == 401
    r = client.post("/auth/resend-confirmation", json={"username": "a\x00b", "password": "x"})
    assert r.status_code == 401


def test_unknown_account_costs_a_hash_check_too(client, monkeypatch):
    checked = []
    monkeypatch.setattr(credentials, "verify_password", lambda password, hash_: checked.append(hash_) and False)
    assert _login(client, "nobody").status_code == 401
    assert checked == [credentials.decoy_hash()]


def _fail(client, *identifiers: str) -> list[int]:
    return [_login(client, identifier, "wrong-password").status_code for identifier in identifiers]


def test_typed_name_under_backoff_is_429_whether_or_not_it_exists(guard_on, client, alice):
    assert _fail(client, *["alice"] * 4) == [401, 401, 401, 429]
    assert _fail(client, *["nobody"] * 4) == [401, 401, 401, 429]


def test_username_and_address_share_one_backoff_without_telling_it(guard_on, client, alice, monkeypatch):
    """Through the address the spent budget looks like a wrong password, and
    the password isn't tested: a 429 would tell whose username it is."""
    _fail(client, "alice", "alice", "alice")
    checked = []
    original = credentials.verify_password
    monkeypatch.setattr(
        credentials, "verify_password", lambda password, hash_: checked.append(hash_) or original(password, hash_)
    )
    r = _login(client, "alice@example.com")
    assert (r.status_code, r.json()) == (401, {"detail": "Incorrect username or password"})
    assert checked == [credentials.decoy_hash()]


class _SmallAccountBudget:
    """The site settings with the account-wide password budget at three attempts."""

    def __init__(self, base):
        self._base = base

    def __getattr__(self, name):
        return 3 if name == "login_backoff_account_threshold" else getattr(self._base, name)


def _login_from(client, address: str, password: str) -> int:
    """Alice's login with `password`, from `address`."""
    data = {"username": "alice", "password": password}
    return client.post("/auth/login", data=data, headers={"x-test-ip": address}).status_code


def test_right_password_signs_in_from_elsewhere_once_the_name_budget_is_spent(guard_on, client, alice, monkeypatch):
    """Regression: wrong passwords spread over addresses spent the account-wide
    budget, and then the owner's right password was refused from every address.
    Now the wrong guesses are only slowed, and the right password signs in from
    another address."""
    real_current = site_settings.current
    monkeypatch.setattr(site_settings, "current", lambda: _SmallAccountBudget(real_current()))
    monkeypatch.setattr(security, "_ACCOUNT_CEILING_PENALTY_SECONDS", 0)
    monkeypatch.setattr(auth_router, "client_ip", lambda request: request.headers["x-test-ip"])
    for n in range(3):
        assert _login_from(client, f"192.0.2.{n + 1}", "wrong-password") == 401
    assert _login_from(client, "192.0.2.50", "wrong-password") == 401
    assert _login_from(client, "192.0.2.60", PASSWORD) == 200


def test_renaming_does_not_give_the_account_a_new_budget(guard_on, client, alice):
    _fail(client, "alice", "alice", "alice")
    _set(alice[0]["id"], username="alicia")
    assert _login(client, "alicia").status_code == 401


def test_every_spelling_of_a_name_spends_one_budget(guard_on, client):
    register(client, "bob")
    assert _fail(client, "BOB", " Bob ", "b0b", "bob") == [401, 401, 401, 429]


def test_signing_in_clears_the_budget(guard_on, client, alice):
    _fail(client, "alice", "alice")
    assert _login(client, "alice").status_code == 200
    assert _fail(client, "alice", "alice") == [401, 401]
    assert _login(client, "alice@example.com").status_code == 200


def test_failed_sign_ins_do_not_keep_the_owner_from_changing_the_password(guard_on, client, alice):
    _, headers = alice
    _fail(client, "alice", "alice", "alice")
    body = {"current_password": PASSWORD, "new_password": NEW_PASSWORD}
    assert client.post("/auth/change_password", json=body, headers=headers).status_code == 200


def test_resetting_the_backoff_clears_every_budget_of_the_account(guard_on, client, alice):
    user, headers = alice
    _fail(client, "alice", "alice", "alice")
    body = {"current_password": "wrong-password", "new_password": NEW_PASSWORD}
    for _ in range(3):
        client.post("/auth/change_password", json=body, headers=headers)
    code_budget = security.authenticator_code_subject(user["id"])
    for _ in range(3):
        security.check_guess_allowed(code_budget, "testclient")
    with SessionLocal() as db:
        credentials.reset_backoff(db.get(User, user["id"]))
    assert security.reserve_guess(code_budget, "testclient")
    assert _login(client, "alice").status_code == 200
    body["current_password"] = PASSWORD
    assert client.post("/auth/change_password", json=body, headers=headers).status_code == 200


def test_password_guesses_with_a_stolen_token_hit_the_backoff(guard_on, client, alice):
    _, headers = alice
    body = {"current_password": "wrong-password", "new_password": NEW_PASSWORD}
    codes = [client.post("/auth/change_password", json=body, headers=headers).status_code for _ in range(4)]
    assert codes == [401, 401, 401, 429]


def test_right_current_password_clears_the_backoff(guard_on, client, alice):
    _, headers = alice
    body = {"current_password": "wrong-password", "new_password": NEW_PASSWORD}
    client.post("/auth/change_password", json=body, headers=headers)
    body["current_password"] = PASSWORD
    assert client.post("/auth/change_password", json=body, headers=headers).status_code == 200
    body["current_password"] = "wrong-password"
    headers = login(client, password=NEW_PASSWORD)
    codes = [client.post("/auth/change_password", json=body, headers=headers).status_code for _ in range(3)]
    assert codes == [401, 401, 401]


def test_new_usernames_cannot_look_like_an_address(client, alice):
    r = client.post(
        "/auth/register",
        json={"accepts_terms": True, "username": "bob@example.com", "email": "b@example.com", "password": PASSWORD},
    )
    assert r.status_code == 422
    _, headers = alice
    r = client.patch("/auth/profile", json={"username": "bob@example.com"}, headers=headers)
    assert r.status_code == 422


def test_app_can_save_the_profile_of_an_older_username_with_an_at_sign(client, alice):
    """It sends every field, the unchanged username included."""
    user, headers = alice
    _set(user["id"], username="old@timer")
    r = client.patch("/auth/profile", json={"username": "old@timer", "language": "es"}, headers=headers)
    assert (r.status_code, r.json()["language"]) == (200, "es")
    r = client.patch("/auth/profile", json={"username": "older@timer"}, headers=headers)
    assert (r.status_code, r.json()["detail"]) == (422, "Username must not contain @")


def test_a_slowed_wrong_password_holds_no_pooled_connection(guard_on, client, alice, monkeypatch):
    """Regression: the account-wide wait ran while the request's session still held
    a pooled connection, so every waiting sign-in pinned one of the pool's
    connections. The wait now runs with the request's connection given back."""
    real_current = site_settings.current
    monkeypatch.setattr(site_settings, "current", lambda: _SmallAccountBudget(real_current()))
    monkeypatch.setattr(auth_router, "client_ip", lambda request: request.headers["x-test-ip"])
    baseline = engine.pool.checkedout()
    held_during_wait: list[int] = []
    monkeypatch.setattr(
        security,
        "time",
        SimpleNamespace(
            time=time.time, sleep=lambda seconds: held_during_wait.append(engine.pool.checkedout() - baseline)
        ),
    )
    for n in range(3):
        assert _login_from(client, f"192.0.2.{n + 1}", "wrong-password") == 401
    assert _login_from(client, "192.0.2.50", "wrong-password") == 401
    assert held_during_wait and all(held == 0 for held in held_during_wait)


def test_a_username_and_an_address_spend_one_account_budget(guard_on, client, alice, monkeypatch):
    """Regression: the account-wide penalty read only the typed string, so a
    username and an e-mail were two budgets. Failures spread over both
    spellings now reach the account's one budget and are slowed."""
    real_current = site_settings.current
    monkeypatch.setattr(site_settings, "current", lambda: _SmallAccountBudget(real_current()))
    waits: list[float] = []
    monkeypatch.setattr(security.time, "sleep", waits.append)
    monkeypatch.setattr(security, "_ACCOUNT_CEILING_PENALTY_SECONDS", 0.5)

    assert _fail(client, "alice", "alice", "alice@example.com") == [401, 401, 401]

    assert waits == [0.5]
