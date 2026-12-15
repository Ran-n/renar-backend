#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 03:01:03.684530
Revised: 2026/12/14 03:43:42.849095

A phone holds its newest five sign-in challenges (a retry after a lost answer
still works), and asking for challenges (unauthenticated) can't fill the
server's store and lock every other phone out."""

import pytest
from _admin_device_helpers import paired, refused

from renar_backend.database import SessionLocal
from renar_backend.users import admin_devices

pytestmark = pytest.mark.regression


def _ask(client, device_id: int) -> str:
    client.cookies.clear()
    return client.post("/admin/devices/challenge", json={"device_id": device_id}).json()["challenge"]


def _sign_in(client, phone, challenge: str):
    client.cookies.clear()
    body = {"device_id": phone.device_id, "challenge": challenge, "signature": phone.sign(challenge)}
    return client.post("/admin/devices/session", json=body)


def test_a_phone_keeps_its_newest_five_challenges(client, enrolled, clock, issued, pairing):
    """Regression: a new challenge replaced the phone's earlier one, so anyone
    asking for challenges kept the real phone's answer from ever working."""
    phone = paired(client, pairing)
    asked = [_ask(client, phone.device_id) for _ in range(6)]

    assert refused(_sign_in(client, phone, asked[0]))  # the sixth ask dropped the oldest
    for challenge in asked[1:]:
        assert _sign_in(client, phone, challenge).status_code == 200


def test_an_earlier_challenge_still_signs_in_after_four_more(client, enrolled, clock, issued, pairing):
    phone = paired(client, pairing)
    first = _ask(client, phone.device_id)
    for _ in range(4):
        _ask(client, phone.device_id)

    assert _sign_in(client, phone, first).status_code == 200


def test_one_phone_asking_over_and_over_cannot_lock_out_another(client, enrolled, clock, issued, pairing):
    """Regression: every challenge took one of the 1000 slots for 60 s, so one
    device id asked 1000 times made every other phone's challenge refused."""
    flooder = paired(client, pairing, name="Flooder")
    other = paired(client, pairing, name="Other")
    with SessionLocal() as db:
        for _ in range(admin_devices._MAX_PENDING + 100):
            admin_devices.new_challenge(db, flooder.device_id)
        assert admin_devices.new_challenge(db, other.device_id)
