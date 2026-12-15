#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/15 01:11:19.530915
Revised: 2026/12/15 01:11:19.530915

A user id in a social route's path is bounded to the integer column: an id
past the limit (or zero) is a 422 before the follow lock or any query runs,
never a 500 from the database.
"""

import pytest

pytestmark = pytest.mark.regression


@pytest.mark.parametrize(
    ("method", "path"),
    [
        ("get", "/users/{}"),
        ("post", "/users/{}/follow"),
        ("delete", "/users/{}/follow"),
        ("post", "/users/{}/report"),
        ("delete", "/users/{}/report"),
        ("get", "/users/{}/following"),
        ("get", "/users/{}/followers"),
        ("get", "/users/{}/media"),
    ],
)
@pytest.mark.parametrize("user_id", [0, 3_000_000_000])
def test_a_user_id_outside_the_integer_column_is_422(client, alice, method, path, user_id):
    _, headers = alice
    r = getattr(client, method)(path.format(user_id), headers=headers)
    assert r.status_code == 422, r.text
