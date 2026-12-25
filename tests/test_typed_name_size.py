#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/25 19:42:35.360532
Revised: 2026/12/25 19:50:21.298198

What someone types as a name is counted by its hash (users/security.py), so its
length takes no memory, and a name longer than any account's is answered like
an unknown one, on every route that takes a password.
"""

import pytest

from renar_backend.users import security

pytestmark = pytest.mark.regression

LONG_NAME = "n" * 200_000
JSON_ROUTES = {
    "/auth/confirm-email": {"code": "123456"},
    "/auth/resend-confirmation": {},
    "/auth/change-unconfirmed-email": {"email": "new@example.com"},
}
ROUTES = ["/auth/login", "/auth/account-deletion", *JSON_ROUTES]


def _send(client, route: str, name: str):
    typed = {"username": name, "password": "wrong-password"}
    if route in JSON_ROUTES:
        return client.post(route, json=typed | JSON_ROUTES[route])
    return client.post(route, data=typed)


def _longest_key() -> int:
    keys = [*security._login_failures_by_key, *security._login_failures_by_account]
    assert keys
    return max(len(repr(key)) for key in keys)


@pytest.mark.parametrize("route", ROUTES)
def test_a_name_past_the_ceiling_is_answered_like_an_unknown_one(guard_on, client, route):
    unknown, long = _send(client, route, "nobody"), _send(client, route, LONG_NAME)

    assert (long.status_code, long.text) == (unknown.status_code, unknown.text)
    assert "Incorrect username or password" in long.text


@pytest.mark.parametrize("route", ROUTES)
@pytest.mark.parametrize("name", [LONG_NAME, "n" * 900])
def test_a_typed_name_takes_the_same_memory_whatever_its_length(guard_on, client, route, name):
    _send(client, route, name)
    assert _longest_key() < 200


@pytest.mark.parametrize("name", [LONG_NAME, "n" * 900])
def test_the_panels_sign_in_counts_a_long_name_the_same_way(guard_on, client, ada, name):
    r = client.post("/admin/login", data={"username": name, "password": "wrong-password"})

    assert r.status_code == 401
    assert _longest_key() < 200


def test_a_long_name_still_runs_out_of_attempts(guard_on, client):
    answers = [_send(client, "/auth/login", LONG_NAME).status_code for _ in range(6)]
    assert answers == [401] * 5 + [429]


def test_an_address_pasted_with_many_spaces_still_signs_in(client, alice):
    r = client.post(
        "/auth/login", data={"username": " " * 300 + "alice@example.com" + " " * 300, "password": "password123"}
    )
    assert r.status_code == 200
