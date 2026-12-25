#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 04:03:59.313118
Revised: 2026/12/26 00:42:09.650555

Managing the app's authenticator while signed in (routers/auth_authenticator.py):
its status, set-up, new recovery codes and turning it off, and the routes that
need its code besides the sign-in (change_password, the account-deletion
page), plus ``admin-reset-totp`` for any account.
"""

import pyotp
import pytest
from _app_authenticator_helpers import (
    begin,
    password_step,
    set_columns,
    signed_in,
    turn_on,
    user_id,
)
from conftest import PASSWORD, login, register

from renar_backend import admin_cli
from renar_backend.database import SessionLocal
from renar_backend.models import User
from renar_backend.routers.auth_authenticator import ALREADY_ON, NONE_ON, ROLE_KEEPS_IT, START_AGAIN
from renar_backend.users import admin_accounts, admin_crypto, recovery_codes
from renar_backend.users.credentials import MISTYPED_CURRENT_DETAIL
from renar_backend.users.sign_in import CODE_REQUIRED, WRONG_CODE

pytestmark = pytest.mark.regression


def _status(client, headers) -> dict:
    return client.get("/auth/authenticator", headers=headers).json()


def test_the_status_follows_the_set_up(client, clock):
    register(client, "alice")
    headers = login(client, "alice")
    assert _status(client, headers) == {"enabled": False, "required": False, "recovery_codes_left": 0}

    turn_on(client, headers, clock)

    assert _status(client, headers) == {"enabled": True, "required": False, "recovery_codes_left": 10}
    assert client.get("/auth/me", headers=headers).json()["authenticator_enabled"] is True


def test_an_admin_is_told_it_is_required(client, ada, clock):
    from _admin_account_helpers import enrol

    totp = enrol(client, clock)[0]
    clock.tick()
    assert _status(client, signed_in(client, totp, clock, username="ada"))["required"] is True


def test_a_second_set_up_is_refused_while_one_is_on(client, armed, clock):
    headers = signed_in(client, armed[0], clock)
    r = begin(client, headers)
    assert (r.status_code, r.json()["detail"]) == (409, ALREADY_ON)


def test_begin_again_replaces_the_secret_being_set_up(client, clock):
    register(client, "alice")
    headers = login(client, "alice")
    first = begin(client, headers).json()["secret"]
    second = begin(client, headers).json()["secret"]
    assert first != second

    stale = client.post("/auth/authenticator/confirm", json={"code": pyotp.TOTP(first).at(clock.now)}, headers=headers)
    assert (stale.status_code, stale.json()["detail"]) == (400, WRONG_CODE)
    done = client.post("/auth/authenticator/confirm", json={"code": pyotp.TOTP(second).at(clock.now)}, headers=headers)
    assert done.status_code == 200 and set(done.json()) == {"recovery_codes"}


@pytest.mark.parametrize("body", [None, {}, {"current_password": ""}, {"current_password": "not-the-password"}])
def test_begin_without_the_right_password_makes_no_secret(client, body):
    """A stolen token alone can't put someone else's authenticator on the account."""
    register(client, "alice")
    headers = login(client, "alice")

    r = client.post("/auth/authenticator/begin", json=body, headers=headers)

    assert (r.status_code, r.json()["detail"]) == (400, MISTYPED_CURRENT_DETAIL)
    confirm = client.post("/auth/authenticator/confirm", json={"code": "123456"}, headers=headers)
    assert (confirm.status_code, confirm.json()["detail"]) == (400, START_AGAIN)  # nothing is being set up
    assert client.get("/auth/me", headers=headers).status_code == 200  # a 400 keeps the session


def test_wrong_passwords_at_begin_run_out_the_change_password_budget(client, guard_on):
    register(client, "alice")
    headers = login(client, "alice")
    answers = [begin(client, headers, "not-the-password").status_code for _ in range(30)]
    assert answers[0] == 400 and answers[-1] == 429
    assert begin(client, headers).status_code == 429  # out of budget: the right one isn't tested either


def test_confirm_without_begin_is_refused(client):
    register(client, "alice")
    r = client.post("/auth/authenticator/confirm", json={"code": "123456"}, headers=login(client, "alice"))
    assert (r.status_code, r.json()["detail"]) == (400, START_AGAIN)


def test_new_recovery_codes_need_a_current_code(client, armed, clock):
    totp, old = armed
    headers = signed_in(client, totp, clock)
    wrong = client.post("/auth/authenticator/recovery-codes", json={"code": "000000"}, headers=headers)
    assert (wrong.status_code, wrong.json()["detail"]) == (400, WRONG_CODE)
    clock.tick()

    r = client.post("/auth/authenticator/recovery-codes", json={"code": totp.at(clock.now)}, headers=headers)

    assert r.status_code == 200 and len(r.json()["recovery_codes"]) == 10
    with SessionLocal() as db:
        assert recovery_codes.use_code(db, user_id(), old[0]) is None
        assert recovery_codes.use_code(db, user_id(), r.json()["recovery_codes"][0]) == 9


@pytest.mark.parametrize("path", ["/auth/authenticator/recovery-codes", "/auth/authenticator/disable"])
def test_managing_without_an_authenticator_is_refused(client, path):
    register(client, "alice")
    r = client.post(path, json={"code": "123456"}, headers=login(client, "alice"))
    assert (r.status_code, r.json()["detail"]) == (400, NONE_ON)


def test_turning_it_off_needs_a_code_and_then_login_asks_for_none(client, armed, clock):
    totp = armed[0]
    headers = signed_in(client, totp, clock)
    wrong = client.post("/auth/authenticator/disable", json={"code": "000000"}, headers=headers)
    assert (wrong.status_code, wrong.json()["detail"]) == (400, WRONG_CODE)
    clock.tick()

    assert (
        client.post("/auth/authenticator/disable", json={"code": totp.at(clock.now)}, headers=headers).status_code
        == 204
    )

    assert password_step(client).status_code == 200
    assert _status(client, headers) == {"enabled": False, "required": False, "recovery_codes_left": 0}


def test_an_account_with_a_role_cannot_turn_it_off(client, ada, clock):
    from _admin_account_helpers import enrol

    totp = enrol(client, clock)[0]
    clock.tick()
    headers = signed_in(client, totp, clock, username="ada")
    clock.tick()
    r = client.post("/auth/authenticator/disable", json={"code": totp.at(clock.now)}, headers=headers)
    assert (r.status_code, r.json()["detail"]) == (409, ROLE_KEEPS_IT)


# ---------------------------------------------------------------- other routes that need the code


def test_changing_the_password_needs_the_code(client, armed, clock):
    totp = armed[0]
    headers = signed_in(client, totp, clock)
    change = {"current_password": PASSWORD, "new_password": "another long password"}
    missing = client.post("/auth/change_password", json=change, headers=headers)
    assert (missing.status_code, missing.json()["detail"]) == (400, WRONG_CODE)
    clock.tick()

    r = client.post("/auth/change_password", json={**change, "code": totp.at(clock.now)}, headers=headers)

    assert r.status_code == 200 and r.json()["access_token"]


def _delete(client, code: str = "", password: str = PASSWORD):
    data = {"username": "alice", "password": password, "code": code}
    return client.post("/auth/account-deletion", data=data)


def _deletion_requested() -> bool:
    with SessionLocal() as db:
        return db.get(User, user_id()).deletion_requested_at is not None


def test_the_deletion_page_asks_for_the_code_only_after_the_password(client, armed, clock):
    assert 'name="code"' in client.get("/auth/account-deletion").text
    assert "Incorrect username or password" in _delete(client, password="not the password").text
    assert WRONG_CODE in _delete(client).text
    assert not _deletion_requested()

    assert "Deletion requested" in _delete(client, code=armed[0].at(clock.now)).text
    assert _deletion_requested()


def _change_unconfirmed(client, code: str | None = None):
    body = {"username": "alice", "password": PASSWORD, "email": "new-alice@example.com"}
    return client.post("/auth/change-unconfirmed-email", json=body if code is None else {**body, "code": code})


def _email() -> str:
    with SessionLocal() as db:
        return db.get(User, user_id()).email


def test_fixing_an_unconfirmed_address_needs_the_code_when_an_authenticator_is_on(client, armed, clock):
    set_columns(user_id(), email_confirmed=False)
    before = _email()

    missing, wrong = _change_unconfirmed(client), _change_unconfirmed(client, "000000")
    assert (missing.status_code, missing.json()["detail"]) == (401, CODE_REQUIRED)
    assert (wrong.status_code, wrong.json()["detail"]) == (401, WRONG_CODE)
    assert _email() == before

    r = _change_unconfirmed(client, armed[0].at(clock.now))
    assert (r.status_code, r.json()["email"]) == (200, "new-alice@example.com")
    assert _email() == "new-alice@example.com"


def test_asking_for_the_code_costs_the_account_no_guess(client, armed, monkeypatch):
    # the app can't know beforehand that the account has an authenticator, so its
    # first, code-less try must not spend the account's code budget
    from renar_backend.users import sign_in

    guesses = []
    monkeypatch.setattr(sign_in, "check_guess_allowed", lambda *a: guesses.append(a))
    set_columns(user_id(), email_confirmed=False)

    assert _change_unconfirmed(client).json()["detail"] == CODE_REQUIRED
    assert guesses == []


# ---------------------------------------------------------------- admin-reset-totp


def test_resetting_an_ordinary_accounts_authenticator(client, armed, capsys):
    assert admin_cli.reset_totp_main(["alice"]) == 0
    assert "alice: authenticator cleared" in capsys.readouterr().out
    assert password_step(client).status_code == 200
    with SessionLocal() as db:
        assert recovery_codes.codes_left(db, user_id()) == 0

    assert admin_cli.reset_totp_main(["alice"]) == 1
    assert "alice has no authenticator and no paired phone" in capsys.readouterr().err
    assert admin_cli.reset_totp_main(["nobody"]) == 1
    assert "no account is called 'nobody'" in capsys.readouterr().err


def test_a_secret_being_set_up_needs_the_key_file_too(client, clock, tmp_path, monkeypatch):
    register(client, "alice")
    begin(client, login(client, "alice"))
    monkeypatch.setattr(admin_accounts.settings, "admin_key_file", str(tmp_path / "gone.key"))
    with SessionLocal() as db, pytest.raises(admin_crypto.AdminKeyError, match="gone.key"):
        admin_accounts.secret_key(db)


def test_a_signed_in_wrong_code_never_signs_the_app_out(client, armed, clock):
    headers = signed_in(client, armed[0], clock)
    client.post("/auth/authenticator/recovery-codes", json={"code": "000000"}, headers=headers)
    assert client.get("/auth/me", headers=headers).status_code == 200
