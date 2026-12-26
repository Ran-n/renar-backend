#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 08:51:46.140446
Revised: 2026/12/26 00:42:09.566855

Phones paired with admin accounts, what is refused: spent or expired codes
and challenges, wrong keys and signatures, what a phone's session still needs
a code for, and every way a phone is cut off.
"""

import re
import threading
import time
import types

import pytest
from _admin_account_helpers import grant, strikes
from _admin_device_helpers import Phone, b64, pair, pair_code, paired, phone_sign_in, refused
from _app_authenticator_helpers import signed_in
from _waits import PATIENCE_S
from conftest import PASSWORD, register
from cryptography.hazmat.primitives.asymmetric import ec
from test_admin_roles import PUBLIC, ROUTES

from renar_backend import admin_cli
from renar_backend.database import SessionLocal
from renar_backend.models import AdminDevice, User
from renar_backend.routers.admin import legal_notices as legal_notices_router
from renar_backend.routers.admin import update as update_router
from renar_backend.users import account_admin, admin_accounts, admin_devices, authenticator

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


# ---------- what a phone's session may do: everything, some of it with a code ----------


def test_a_phone_session_pairs_another_phone_with_a_code(client, enrolled, clock, issued, pairing):
    assert phone_sign_in(client, paired(client, pairing)).status_code == 200
    before = len(issued)
    assert client.post("/admin/devices/pair-code", data={"code": "000000"}).status_code == 401
    assert len(issued) == before

    second = Phone()
    r = pair(client, second, pair_code(client, enrolled, clock, issued=issued), name="Second")

    assert r.status_code == 200
    second.device_id = r.json()["device_id"]
    assert phone_sign_in(client, second).status_code == 200


def test_a_phone_session_makes_recovery_codes_with_a_code_and_can_only_copy_them(
    client, enrolled, clock, issued, pairing
):
    """The admin app's web view can't save a file the page made, nor print:
    "Saved renar-recovery-codes.txt" there would be a lie."""
    assert phone_sign_in(client, paired(client, pairing)).status_code == 200
    assert client.post("/admin/security/recovery-codes", data={"code": "000000"}).status_code == 401
    clock.tick()

    r = client.post("/admin/security/recovery-codes", data={"code": enrolled.at(clock.now)})

    assert r.status_code == 200 and 'id="rc-copy"' in r.text
    assert 'id="rc-download"' not in r.text and 'id="rc-print"' not in r.text


def test_a_phone_session_sends_the_legal_notices(client, enrolled, clock, issued, pairing, monkeypatch):
    sent = []
    monkeypatch.setattr(legal_notices_router, "_send_in_background", lambda: sent.append(True))
    assert phone_sign_in(client, paired(client, pairing)).status_code == 200

    r = client.post("/admin/legal-notices/send", data={"confirm": "yes"}, follow_redirects=False)

    assert r.status_code == 303 and sent == [True]


# what asks a phone's session for an authenticator code (401 without one)
CODE_ROUTES = {"/devices/pair-code", "/devices/{device_id}/acknowledge", "/security/recovery-codes"}
# never sent by the walk below: these ask the forges and would start a real update
UPDATE_ROUTES = {"/update", "/update/status"}


def test_a_phone_session_is_refused_nothing_for_being_a_phone(client, enrolled, clock, issued, pairing):
    """The owner's decision of 2026-12-19: whatever an admin may do, the admin's phone may."""
    assert phone_sign_in(client, paired(client, pairing)).status_code == 200
    for (method, path), who in ROUTES.items():
        if who == PUBLIC or path in UPDATE_ROUTES:
            continue
        r = client.request(method, "/admin" + re.sub(r"\{\w+\}", "999999", path), follow_redirects=False)
        if method == "POST" and path in CODE_ROUTES:
            assert r.status_code == 401, (method, path)
        else:
            assert r.status_code not in (401, 403), (method, path, r.status_code)


def test_a_phone_session_reaches_the_server_update(client, enrolled, clock, issued, pairing, monkeypatch):
    stub = types.SimpleNamespace(blocked_reason="stubbed: nothing is updated", available=False)
    monkeypatch.setattr(update_router.update_check, "check", lambda _version: stub)
    assert phone_sign_in(client, paired(client, pairing)).status_code == 200

    r = client.post("/admin/update")

    assert (r.status_code, r.json()["detail"]) == (409, "stubbed: nothing is updated")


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


@pytest.mark.parametrize("with_authenticator", [True, False])
def test_resetting_a_lost_phone_removes_the_paired_ones(
    client, enrolled, clock, issued, pairing, capsys, with_authenticator
):
    phone = paired(client, pairing)
    if not with_authenticator:
        with SessionLocal() as db:
            authenticator.clear(db, _ada_id())

    assert admin_cli.reset_totp_main(["ada"]) == 0

    said = capsys.readouterr().out
    assert "paired phones removed: 1" in said and ("authenticator cleared" in said) is with_authenticator
    assert refused(phone_sign_in(client, phone))
    with SessionLocal() as db:
        assert db.query(AdminDevice).count() == 0


def _new_password() -> None:
    with SessionLocal() as db:
        account_admin.set_password(db, db.get(User, _ada_id()), "another-Passw0rd!")


@pytest.mark.parametrize("change", [_new_password, lambda: admin_cli.reset_totp_main(["ada"])])
def test_a_code_made_before_the_password_or_authenticator_changed_is_refused(client, enrolled, clock, issued, change):
    """Either change may come from a command, another process, so the code must die by itself."""
    code = pair_code(client, enrolled, clock, issued=issued)
    change()
    assert refused(pair(client, Phone(), code))
    with SessionLocal() as db:
        assert db.query(AdminDevice).count() == 0


def test_a_pairing_waits_for_a_password_change_in_progress(client, enrolled, clock, issued):
    code = pair_code(client, enrolled, clock, issued=issued)
    outcome = []

    def pair_meanwhile():
        with SessionLocal() as db:
            try:
                outcome.append(admin_devices.pair(db, code, "Pixel", public_key_b64=Phone().public_key()))
            except admin_devices.DeviceRefused as exc:
                outcome.append(str(exc))

    worker = threading.Thread(target=pair_meanwhile, daemon=True)
    with SessionLocal() as change:
        change.get(User, _ada_id()).password_hash = "a new hash"
        admin_devices.forget_all(change, _ada_id())
        worker.start()
        worker.join(0.5)
        assert worker.is_alive(), "the pairing didn't wait for the password change"
        change.commit()
    worker.join(PATIENCE_S)
    assert len(outcome) == 1 and "changed after the code was made" in str(outcome[0])


def test_a_restart_only_means_asking_again(client, enrolled, clock, issued, pairing):
    phone = paired(client, pairing)
    admin_devices.reset()  # the in-memory challenges are gone
    assert phone_sign_in(client, phone).status_code == 200
