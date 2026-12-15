#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 04:33:23.403685
Revised: 2026/12/14 04:33:23.403685


The authenticator set-up page after a wrong code: when a concurrent request
has cleared the pending secret, the page starts over at sign-in rather than
rendering a QR code from no secret."""

import pytest
from _admin_account_helpers import sign_in

from renar_backend.users import authenticator

pytestmark = pytest.mark.regression


def test_a_wrong_code_with_the_secret_cleared_starts_over(client, ada, monkeypatch):
    sign_in(client)
    client.get("/admin/enrol")
    monkeypatch.setattr(authenticator, "pending_secret", lambda db, user_id: None)

    r = client.post("/admin/enrol", data={"code": "000000"}, follow_redirects=False)

    assert r.status_code == 303
    assert r.headers["location"] == "/admin/login"
