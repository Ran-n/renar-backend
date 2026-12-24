#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/30 23:19:29.299709
Revised: 2026/12/24 20:21:41.411113

Recovery codes for admin accounts (users/recovery_codes.py and the Security
page): ten shown once at the end of the authenticator set-up, each signing
in once in place of an authenticator code, replaced together from the
Security page, and gone after an authenticator reset or a revoke.
"""

import threading

from _admin_account_helpers import enrol, grant, recovery_codes, sign_in, strikes
from _waits import PATIENCE_S

from renar_backend import admin_cli
from renar_backend.database import SessionLocal
from renar_backend.models import AuthenticatorRecoveryCode
from renar_backend.users import admin_accounts, admin_login
from renar_backend.users import recovery_codes as codes_store


def _fresh(client):
    client.cookies.clear()


def test_set_up_ends_with_ten_distinct_codes(client, ada, clock):
    _totp, codes = enrol(client, clock)

    assert len(codes) == 10 == len(set(codes))
    with SessionLocal() as db:
        stored = [row.code_hash for row in db.query(AuthenticatorRecoveryCode)]
    assert len(stored) == 10 and not set(codes) & set(stored)  # only hashes are kept


def test_a_recovery_code_signs_in_once_and_shows_how_many_are_left(client, ada, clock):
    _totp, codes = enrol(client, clock)
    _fresh(client)

    r = sign_in(client, code=codes[0].upper().replace("-", " "))  # typed loosely

    assert (r.status_code, r.headers["location"]) == (303, "/admin/security?used=1")
    assert "You signed in with a recovery code. 9 left." in client.get(r.headers["location"]).text
    _fresh(client)
    assert sign_in(client, code=codes[0]).status_code == 401


def test_a_wrong_recovery_code_is_a_strike(client, ada, clock):
    enrol(client, clock)
    _fresh(client)

    assert sign_in(client, code="aaaa-bbbb-cccc").status_code == 401
    assert strikes() == 1


def test_two_sign_ins_with_one_recovery_code_let_one_in(client, ada, clock):
    _totp, codes = enrol(client, clock)
    barrier = threading.Barrier(2)
    results = []

    def attempt():
        with SessionLocal() as db:
            barrier.wait()
            results.append(admin_login.check_code(db, ada["id"], codes[1]))

    threads = [threading.Thread(target=attempt) for _ in range(2)]
    for thread in threads:
        thread.start()
    for thread in threads:
        thread.join(timeout=PATIENCE_S)

    assert sorted(isinstance(r, admin_login.SignIn) for r in results) == [False, True]


def test_new_codes_replace_the_old_ones(client, ada, clock):
    totp, old = enrol(client, clock)
    clock.tick()

    r = client.post("/admin/security/recovery-codes", data={"code": totp.at(clock.now)})

    new = recovery_codes(r.text)
    assert len(new) == 10 and not set(new) & set(old)
    _fresh(client)
    assert sign_in(client, code=old[0]).status_code == 401
    _fresh(client)
    assert sign_in(client, code=new[0]).status_code == 303


def test_new_codes_need_a_right_authenticator_code(client, ada, clock):
    _totp, old = enrol(client, clock)

    r = client.post("/admin/security/recovery-codes", data={"code": "000000"})

    assert r.status_code == 401 and strikes() == 0  # signed in already: no abuse strike
    _fresh(client)
    assert sign_in(client, code=old[0]).status_code == 303  # the old ones still work


def test_the_security_page_shows_the_count(client, ada, clock):
    enrol(client, clock)

    assert "Recovery codes left: <strong>10</strong> of 10." in client.get("/admin/security").text


def test_resetting_the_authenticator_deletes_the_codes(client, ada, clock):
    _totp, codes = enrol(client, clock)

    assert admin_cli.reset_totp_main(["ada"]) == 0

    with SessionLocal() as db:
        assert codes_store.codes_left(db, ada["id"]) == 0
    _fresh(client)
    assert sign_in(client, code=codes[0]).headers["location"] == "/admin/enrol"  # password alone: enrol again


def test_revoking_the_role_keeps_the_authenticator_and_its_codes(client, ada, clock, make_user):
    # one authenticator per account: it goes on guarding the app's sign-in
    make_user("bob")
    grant("bob")
    enrol(client, clock)

    with SessionLocal() as db:
        admin_accounts.revoke(db, "ada")
        assert codes_store.codes_left(db, ada["id"]) == codes_store.CODES_PER_ACCOUNT


def test_codes_are_recognised_by_shape():
    assert codes_store.looks_like_recovery_code("abcd-efgh-jkmn")
    assert codes_store.looks_like_recovery_code("ABCD EFGH JKMN")
    assert not codes_store.looks_like_recovery_code("123456")
    assert not codes_store.looks_like_recovery_code("abcd-efgh")
