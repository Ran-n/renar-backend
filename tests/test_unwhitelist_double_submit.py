#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 18:50:00.000000
Revised: 2026/12/14 18:50:00.000000

Withdrawing review rights (moderation/account_measures.py unwhitelist_review)
is refused with 409 when the account holds no whitelist row: a double submit
or a never-whitelisted account records no decision and sends no e-mail.
"""

import pytest
from test_moderation_decisions import _decisions, _post
from test_moderation_decisions import sent as _sent_fixture

from renar_backend.database import SessionLocal
from renar_backend.models import ReviewWhitelist

sent = _sent_fixture  # the shared fake mail server

pytestmark = pytest.mark.regression


def test_a_second_withdrawal_is_refused_and_records_nothing(client, admin_enabled, alice, sent):
    uid = alice[0]["id"]
    assert _post(client, admin_enabled, f"/users/{uid}/whitelist-review").status_code == 303
    assert _post(client, admin_enabled, f"/users/{uid}/unwhitelist-review", reason="spam").status_code == 303
    assert len(_decisions()) == 1 and len(sent["mails"]) == 1

    r = _post(client, admin_enabled, f"/users/{uid}/unwhitelist-review", reason="spam")

    assert r.status_code == 409
    assert len(_decisions()) == 1
    assert len(sent["mails"]) == 1


def test_withdrawing_from_a_never_whitelisted_account_is_refused(client, admin_enabled, alice, sent):
    uid = alice[0]["id"]
    assert _post(client, admin_enabled, f"/users/{uid}/unwhitelist-review", reason="spam").status_code == 409
    assert _post(client, admin_enabled, f"/users/{uid}/unwhitelist-review").status_code == 409

    assert _decisions() == []
    assert sent["mails"] == []


def test_a_routine_withdrawal_twice_is_refused_the_second_time(client, admin_enabled, alice, sent):
    uid = alice[0]["id"]
    assert _post(client, admin_enabled, f"/users/{uid}/whitelist-review").status_code == 303
    assert _post(client, admin_enabled, f"/users/{uid}/unwhitelist-review").status_code == 303
    assert _post(client, admin_enabled, f"/users/{uid}/unwhitelist-review").status_code == 409

    with SessionLocal() as db:
        assert db.query(ReviewWhitelist).count() == 0
    assert _decisions() == []
