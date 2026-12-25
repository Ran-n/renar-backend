#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/25 19:42:35.450022
Revised: 2026/12/25 21:01:47.721832

Two requests changing one account at once: an address is only confirmed by the
code mailed to it, and nobody signs in with a password that was just replaced.
The competing change is made at the moment that matters: right after a password
was checked, or while another transaction holds the account's row.
"""

from concurrent.futures import ThreadPoolExecutor, wait

import pytest
from _app_authenticator_helpers import bearer, challenge, code_step, password_step, user_id
from _waits import PATIENCE_S
from conftest import PASSWORD, hard_delete, register
from sqlalchemy.exc import OperationalError

from renar_backend.database import SessionLocal
from renar_backend.models import List, LoginEvent, User, utcnow
from renar_backend.users import account_admin, credentials, email_confirmation, sign_in
from renar_backend.users.auth import create_access_token
from renar_backend.users.login_challenge import EXPIRED

pytestmark = pytest.mark.regression

CODE = "424242"
NEW_PASSWORD = "another-password"


def _user(uid: int) -> User:
    with SessionLocal() as db:
        return db.get(User, uid)


def _set_password(uid: int) -> None:
    with SessionLocal() as db:
        account_admin.set_password(db, db.get(User, uid), NEW_PASSWORD)


def _while_held(uid: int, send, **changes):
    """What ``send`` gets when it starts while another transaction, which then
    commits ``changes``, holds the account's row."""
    with SessionLocal() as other, ThreadPoolExecutor(1) as pool:
        row = other.query(User).filter(User.id == uid).with_for_update().one()
        for name, value in changes.items():
            setattr(row, name, value)
        other.flush()
        answer = pool.submit(send)
        wait([answer], timeout=1)
        other.commit()
        return answer.result(timeout=PATIENCE_S)


# ---------------------------------------------------------------- addresses


@pytest.fixture
def mailed(monkeypatch) -> list[tuple[str, str]]:
    """(address, purpose) of every code sent; each code is CODE."""
    sent: list[tuple[str, str]] = []
    monkeypatch.setattr(email_confirmation, "generate_code", lambda: CODE)
    monkeypatch.setattr(
        email_confirmation,
        "send_confirmation_email",
        lambda address, code, purpose, *, user_id: sent.append((address, purpose)),
    )
    return sent


@pytest.fixture
def unconfirmed(client, alice, mailed) -> tuple[int, dict]:
    uid = alice[0]["id"]
    with SessionLocal() as db:
        db.get(User, uid).email_confirmed = False
        db.commit()
    return uid, alice[1]


def test_an_address_confirmed_meanwhile_is_not_rewritten(client, unconfirmed):
    uid, headers = unconfirmed

    def change():
        return client.post(
            "/auth/change-unconfirmed-email-session", json={"email": "other@example.com"}, headers=headers
        )

    r = _while_held(uid, change, email_confirmed=True)

    assert (r.status_code, _user(uid).email) == (400, "alice@example.com")


def test_a_code_sent_again_goes_to_the_address_it_will_confirm(client, unconfirmed, mailed):
    uid, headers = unconfirmed

    r = _while_held(
        uid, lambda: client.post("/auth/resend-confirmation-session", headers=headers), email="fixed@example.com"
    )

    assert (r.status_code, mailed[-1]) == (204, ("fixed@example.com", "register"))


def test_an_authorised_change_goes_on_with_the_address_pending_now(client, alice, mailed):
    uid, headers = alice[0]["id"], alice[1]
    assert client.patch("/auth/profile", json={"email": "first@example.com"}, headers=headers).status_code == 200

    def authorise():
        return client.post("/auth/confirm-email-session", json={"code": CODE}, headers=headers)

    assert _while_held(uid, authorise, pending_email="second@example.com").status_code == 200
    assert mailed[-1] == ("second@example.com", "change_confirm")


def test_a_change_finished_meanwhile_is_not_started_again(client, alice, mailed):
    uid, headers = alice[0]["id"], alice[1]

    def save():
        return client.patch("/auth/profile", json={"email": "new@example.com"}, headers=headers)

    r = _while_held(uid, save, email="new@example.com")

    assert (r.status_code, r.json()["email"], r.json()["pending_email"]) == (200, "new@example.com", None)
    assert mailed[1:] == []  # only the registration's own code


def test_an_account_deleted_meanwhile_is_refused(alice):
    uid = alice[0]["id"]
    with SessionLocal() as mine:
        user = mine.get(User, uid)
        hard_delete(uid)
        with pytest.raises(credentials.HTTPException) as refused:
            credentials.lock_unchanged(user, mine)
    assert (refused.value.status_code, refused.value.detail) == (401, credentials.WRONG_CREDENTIALS_DETAIL)


# ---------------------------------------------------------------- passwords


def test_rows_an_import_is_still_writing_hold_up_no_sign_in(client, alice):
    """An import may wait for TMDB with rows of the user not committed yet."""
    uid = alice[0]["id"]
    sign_in_data = {"username": "alice", "password": PASSWORD}
    with SessionLocal() as importing, ThreadPoolExecutor(1) as pool:
        importing.add(List(user_id=uid, name="imported"))
        importing.flush()
        answer = pool.submit(client.post, "/auth/login", data=sign_in_data)
        done, _ = wait([answer], timeout=PATIENCE_S / 4)
        importing.rollback()
    assert done, "the sign-in waited for the import"
    assert answer.result().status_code == 200


def _replace_after(monkeypatch, module, name: str, *, uid: int) -> None:
    """Have the password replaced as soon as ``module.name`` has answered, once."""
    real, done = getattr(module, name), []

    def answer_then_replace(*args, **kwargs):
        result = real(*args, **kwargs)
        if not done:
            done.append(True)
            _set_password(uid)
        return result

    monkeypatch.setattr(module, name, answer_then_replace)


def _logins(uid: int) -> int:
    with SessionLocal() as db:
        return db.query(LoginEvent).filter(LoginEvent.user_id == uid).count()


def test_a_password_replaced_while_it_was_checked_signs_nobody_in(client, monkeypatch):
    uid = register(client, "alice")["id"]
    _replace_after(monkeypatch, credentials, "verify_password", uid=uid)

    r = password_step(client)

    assert (r.status_code, r.json()) == (401, {"detail": "Incorrect username or password"})
    assert _logins(uid) == 0
    assert password_step(client, password=NEW_PASSWORD).status_code == 200


def test_a_password_replaced_during_the_code_step_signs_nobody_in(client, armed, clock, monkeypatch):
    token = challenge(client)
    before = _logins(user_id())
    _replace_after(monkeypatch, sign_in, "require_code", uid=user_id())

    r = code_step(client, token, armed[0].at(clock.now))

    assert (r.status_code, r.json()) == (401, {"detail": EXPIRED})
    assert _logins(user_id()) == before


def test_two_password_changes_at_once_do_not_both_pass(client, alice, monkeypatch):
    _replace_after(monkeypatch, credentials, "verify_password", uid=alice[0]["id"])

    r = client.post(
        "/auth/change_password", json={"current_password": PASSWORD, "new_password": "third-password"}, headers=alice[1]
    )

    assert (r.status_code, r.json()) == (401, {"detail": "Current password is incorrect"})
    assert password_step(client, password=NEW_PASSWORD).status_code == 200


@pytest.mark.parametrize("by_the_owner", [True, False])
def test_a_password_change_ends_the_sign_in_it_waited_for(client, alice, by_the_owner):
    uid, headers = alice[0]["id"], alice[1]

    def change():
        if by_the_owner:
            body = {"current_password": PASSWORD, "new_password": NEW_PASSWORD}
            assert client.post("/auth/change_password", json=body, headers=headers).status_code == 200
        else:
            _set_password(uid)

    with SessionLocal() as signing_in, ThreadPoolExecutor(1) as pool:
        credentials.lock_unchanged(signing_in.get(User, uid), signing_in)
        changing = pool.submit(change)
        wait([changing], timeout=1)
        token = create_access_token(uid)
        signing_in.commit()
        changing.result(timeout=PATIENCE_S)

    assert client.get("/auth/me", headers=bearer(token)).status_code == 401


def test_the_token_is_made_while_the_account_is_held(client, monkeypatch):
    uid = register(client, "alice")["id"]
    held = []

    def made_while_held(user_id: int) -> str:
        with SessionLocal() as other:
            try:
                other.query(User.id).filter(User.id == user_id).with_for_update(nowait=True).one()
            except OperationalError:
                held.append(utcnow())
        return create_access_token(user_id)

    monkeypatch.setattr(sign_in, "create_access_token", made_while_held)

    assert password_step(client).status_code == 200
    assert len(held) == 1 and _logins(uid) == 1
