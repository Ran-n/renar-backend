#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 03:01:03.334652
Revised: 2026/12/15 12:12:39.790603

The admin panel's authenticator set-up counts its codes against the account's
code budget, as every other code step does (routers/admin/enrol.py)."""

import pytest
from _admin_account_helpers import sign_in

pytestmark = pytest.mark.regression


def test_wrong_set_up_codes_spend_the_account_budget(client, ada, guard_on):
    """Regression: the set-up confirm checked no budget, only the IP strike, so
    guesses at the pending secret were never capped."""
    sign_in(client)
    client.get("/admin/enrol")
    for _ in range(5):  # login_backoff_threshold guesses per account and address
        assert client.post("/admin/enrol", data={"code": "000000"}, follow_redirects=False).status_code == 401

    r = client.post("/admin/enrol", data={"code": "000000"}, follow_redirects=False)

    assert r.status_code == 429
    assert "Too many wrong codes for this account" in r.text


def test_a_spent_budget_with_nothing_pending_any_more_starts_over(client, ada, guard_on):
    from renar_backend.database import SessionLocal
    from renar_backend.models import UserAuthenticator

    sign_in(client)
    client.get("/admin/enrol")
    for _ in range(5):
        client.post("/admin/enrol", data={"code": "000000"}, follow_redirects=False)
    with SessionLocal() as db:  # a reset elsewhere cleared the set-up meanwhile
        db.query(UserAuthenticator).update({UserAuthenticator.pending_secret_enc: None})
        db.commit()

    r = client.post("/admin/enrol", data={"code": "000000"}, follow_redirects=False)

    assert (r.status_code, r.headers["location"]) == (303, "/admin/login")
