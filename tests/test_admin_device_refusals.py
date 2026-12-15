#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 08:51:46.140446
Revised: 2026/12/10 04:08:20.707225

Phones paired with admin accounts, what is refused: spent or expired codes
and challenges, wrong keys and signatures, a phone's session doing what
needs the password, and every way a phone is cut off.
"""

import time

import pytest
from _admin_account_helpers import grant, strikes
from _admin_device_helpers import Phone, b64, pair, pair_code, paired, phone_sign_in, refused
from _app_authenticator_helpers import signed_in
from conftest import PASSWORD, register
from cryptography.hazmat.primitives.asymmetric import ec

from renar_backend.database import SessionLocal
from renar_backend.models import AdminDevice, User
from renar_backend.users import admin_accounts, admin_devices

# ---------- what is refused ----------


def test_a_pairing_code_works_once(client, enrolled, clock, issued):
    code = pair_code(client, enrolled, clock, issued=issued)
    assert pair(client, Phone(), code).status_code == 200
    assert refused(pair(client, Phone(), code))


def test_a_pairing_code_expires(client, enrolled, clock, issued, monkeypatch):
    code = pair_code(client, enrolled, clock, issued=issued)
    later = time.monotonic() + admin_devices.PAIRING_SECONDS + 1
    monkeypatch.setattr(admin_devices.time, "monotonic", lambda: later)
    assert refused(pair(client, Phone(), code))


@pytest.mark.parametrize(
    "public_key",
    ["not base64 !!", b64(b"not a key"), "x" * 600],
)
def test_a_key_that_isnt_a_p256_key_is_refused(client, enrolled, clock, issued, public_key):
    code = pair_code(client, enrolled, clock, issued=issued)
    r = client.post("/admin/devices/pair", json={"code": code, "name": "x", "public_key": public_key})
    assert r.status_code in (401, 422)
    with SessionLocal() as db:
        assert db.query(AdminDevice).count() == 0


def test_a_key_on_another_curve_is_refused(client, enrolled, clock, issued):
    code = pair_code(client, enrolled, clock, issued=issued)
    assert refused(pair(client, Phone(ec.SECP384R1()), code))


def test_a_wrong_signature_is_refused_and_is_a_strike(client, enrolled, clock, issued, pairing):
    phone = paired(client, pairing)
    before = strikes()
    thief = Phone()
    thief.device_id = phone.device_id
    assert refused(phone_sign_in(client, thief))
    assert strikes() == before + 1


def test_a_signature_for_another_host_is_refused(client, enrolled, clock, issued, pairing):
    phone = paired(client, pairing)
    assert refused(phone_sign_in(client, phone, host="evil.example"))


def test_a_challenge_works_once_and_only_for_its_phone(client, enrolled, clock, issued, pairing):
    phone = paired(client, pairing)
    other = paired(client, pairing, name="Other")
    client.cookies.clear()
    challenge = client.post("/admin/devices/challenge", json={"device_id": phone.device_id}).json()["challenge"]

    as_other = {"device_id": other.device_id, "challenge": challenge, "signature": other.sign(challenge)}
    assert refused(client.post("/admin/devices/session", json=as_other))  # spent, and not its own
    mine = {"device_id": phone.device_id, "challenge": challenge, "signature": phone.sign(challenge)}
    assert refused(client.post("/admin/devices/session", json=mine))


def test_a_challenge_expires(client, enrolled, clock, issued, monkeypatch, pairing):
    phone = paired(client, pairing)
    client.cookies.clear()
    challenge = client.post("/admin/devices/challenge", json={"device_id": phone.device_id}).json()["challenge"]
    later = time.monotonic() + admin_devices.CHALLENGE_SECONDS + 1
    monkeypatch.setattr(admin_devices.time, "monotonic", lambda: later)
    body = {"device_id": phone.device_id, "challenge": challenge, "signature": phone.sign(challenge)}
    assert refused(client.post("/admin/devices/session", json=body))


CHALLENGE_LENGTH = 43  # 32 random bytes, base64url without padding


def _assert_decoy_answer(client, device_id: int) -> None:
    """An id with no usable phone gets the answer a real phone gets (200 with one
    challenge of the same length), is struck, and its challenge never signs in."""
    before = strikes()
    r = client.post("/admin/devices/challenge", json={"device_id": device_id})

    assert r.status_code == 200 and set(r.json()) == {"challenge"}
    assert len(r.json()["challenge"]) == CHALLENGE_LENGTH
    assert strikes() == before + 1
    body = {"device_id": device_id, "challenge": r.json()["challenge"], "signature": b64(b"x" * 64)}
    assert refused(client.post("/admin/devices/session", json=body))


def test_an_unknown_phone_gets_a_decoy_challenge_that_never_signs_in(client, enrolled, clock, issued, pairing):
    phone = paired(client, pairing)
    real = client.post("/admin/devices/challenge", json={"device_id": phone.device_id})
    assert (real.status_code, len(real.json()["challenge"])) == (200, CHALLENGE_LENGTH)
    _assert_decoy_answer(client, 999999)


def test_a_banned_accounts_phone_gets_a_decoy_challenge_that_never_signs_in(client, enrolled, clock, issued, pairing):
    """Regression: a banned account's phone id answered 401 here while a real
    phone answered 200, which told the two apart."""
    phone = paired(client, pairing)
    with SessionLocal() as db:
        db.get(User, _ada_id()).banned = True
        db.commit()
    _assert_decoy_answer(client, phone.device_id)


@pytest.mark.parametrize(
    "body",
    [{}, {"device_id": "x"}, {"device_id": 1, "challenge": "c" * 65, "signature": "s"}, [], "text"],
)
def test_malformed_bodies_are_refused_without_a_crash(client, enrolled, body):
    for route in ("pair", "session"):
        assert client.post(f"/admin/devices/{route}", json=body).status_code in (401, 422)
    # the challenge route answers every well-formed id alike (200, see the decoy tests): only a 422 for a bad body
    assert client.post("/admin/devices/challenge", json=body).status_code in (200, 422)


# ---------- what a phone's session may not do ----------


def test_a_phone_session_cant_pair_another_phone_or_make_recovery_codes(client, enrolled, clock, issued, pairing):
    phone = paired(client, pairing)
    assert phone_sign_in(client, phone).status_code == 200
    clock.tick()
    code = enrolled.at(clock.now)

    for path in ("/admin/devices/pair-code", "/admin/security/recovery-codes"):
        r = client.post(path, data={"code": code}, follow_redirects=False)
        assert r.status_code == 403 and "password" in r.text


# ---------- every way a phone is cut off ----------


def _ada_id() -> int:
    with SessionLocal() as db:
        return db.query(User).filter_by(username="ada").one().id


def test_removing_a_phone_ends_its_session(client, enrolled, clock, issued, pairing):
    phone = paired(client, pairing)
    assert phone_sign_in(client, phone).status_code == 200
    with SessionLocal() as db:
        admin_devices.remove(db, _ada_id(), phone.device_id)
        db.commit()
    assert client.get("/admin/", follow_redirects=False).status_code == 303


def test_a_revoked_account_loses_its_phones(client, enrolled, clock, issued, pairing):
    phone = paired(client, pairing)
    register(client, "bea")
    grant("bea")  # ada can't be the last admin
    with SessionLocal() as db:
        admin_accounts.revoke(db, "ada")
    assert refused(phone_sign_in(client, phone))
    with SessionLocal() as db:
        assert db.query(AdminDevice).count() == 0


def test_a_code_made_before_the_role_was_revoked_is_refused_not_a_crash(client, enrolled, clock, issued):
    """The code outlives the role: pairing with it answers the usual refusal
    (it used to insert a phone for a deleted admin account: a 500)."""
    code = pair_code(client, enrolled, clock, issued=issued)
    register(client, "bea")
    grant("bea")  # ada can't be the last admin
    with SessionLocal() as db:
        admin_accounts.revoke(db, "ada")
    assert refused(pair(client, Phone(), code))
    with SessionLocal() as db:
        assert db.query(AdminDevice).count() == 0


def test_a_code_made_before_a_ban_is_refused(client, enrolled, clock, issued):
    code = pair_code(client, enrolled, clock, issued=issued)
    with SessionLocal() as db:
        db.get(User, _ada_id()).banned = True
        db.commit()
    assert refused(pair(client, Phone(), code))


def test_a_banned_account_loses_its_phones(client, enrolled, clock, issued, pairing):
    phone = paired(client, pairing)
    with SessionLocal() as db:
        db.get(User, _ada_id()).banned = True
        db.commit()
    assert refused(phone_sign_in(client, phone))


def test_a_new_app_password_forgets_the_phones(client, enrolled, clock, issued, pairing):
    paired(client, pairing)
    clock.tick()
    headers = signed_in(client, enrolled, clock, username="ada")  # the app's sign-in asks an admin for the code too
    clock.tick()
    r = client.post(
        "/auth/change_password",
        json={"current_password": PASSWORD, "new_password": "another-Passw0rd!", "code": enrolled.at(clock.now)},
        headers=headers,
    )
    assert r.status_code in (200, 204)
    with SessionLocal() as db:
        assert db.query(AdminDevice).count() == 0


def test_a_restart_only_means_asking_again(client, enrolled, clock, issued, pairing):
    phone = paired(client, pairing)
    admin_devices.reset()  # the in-memory challenges are gone
    assert phone_sign_in(client, phone).status_code == 200
