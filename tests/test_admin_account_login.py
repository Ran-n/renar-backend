#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/30 22:08:39.260928
Revised: 2026/12/24 20:21:41.340245

Signing in to the admin panel with a renar account that has a role
(users/admin_login.py, users/authenticator.py, routers/admin/login.py and
enrol.py): the first sign-in sets up an authenticator, later ones need its
code, each code works once (also after a restart and when two sign-ins race),
and a revoke, role change, password change or authenticator reset ends the
account's sessions.
"""

import re
import threading

import pytest
from _admin_account_helpers import enrol, grant, sign_in, strikes
from _waits import PATIENCE_S

from renar_backend import admin_cli
from renar_backend.database import SessionLocal
from renar_backend.models import AdminRole, User, UserAuthenticator, utcnow
from renar_backend.users import admin_accounts, admin_login, admin_session, authenticator
from renar_backend.users.auth import create_access_token, hash_password

# ---------------------------------------------------------------- enrolment


def test_the_panel_opens_with_only_an_account_configured(client, ada):
    assert client.get("/admin/login").status_code == 200  # no .env login, no 503


def test_first_sign_in_goes_to_enrolment_and_nothing_else_opens(client, ada):
    r = sign_in(client)

    assert (r.status_code, r.headers["location"]) == (303, "/admin/enrol")
    page = client.get("/admin/enrol")
    assert "Set up your authenticator" in page.text and "<svg" in page.text
    assert client.get("/admin/users", follow_redirects=False).headers["location"].startswith("/admin/login")
    assert client.get("/admin/login", follow_redirects=False).headers["location"] == "/admin/enrol"


def test_the_enrolment_secret_stays_the_same_across_reloads(client, ada):
    sign_in(client)
    first = client.get("/admin/enrol").text
    again = client.get("/admin/enrol").text

    pick = re.compile(r'<div class="secret">([A-Z2-7]+)</div>')
    assert pick.search(first).group(1) == pick.search(again).group(1)


def test_a_wrong_enrolment_code_is_refused_with_a_strike(client, ada):
    sign_in(client)
    client.get("/admin/enrol")

    r = client.post("/admin/enrol", data={"code": "000000"}, follow_redirects=False)

    assert r.status_code == 401
    assert "Wrong code." in r.text
    assert strikes() == 1
    with SessionLocal() as db:
        assert not authenticator.is_enabled(db, ada["id"])


def test_the_right_enrolment_code_opens_the_panel(client, ada, clock):
    enrol(client, clock)[0]

    assert client.get("/admin/users").status_code == 200
    with SessionLocal() as db:
        sealed = db.get(UserAuthenticator, ada["id"]).secret_enc
    assert sealed is not None and b"JBSW" not in sealed  # stored sealed, never as text


def test_a_pending_secret_that_no_longer_opens_starts_over(client, ada, monkeypatch, tmp_path):
    sign_in(client)
    client.get("/admin/enrol")
    # another key in place of the one that sealed it (a missing one would be the server's error instead)
    (tmp_path / "another.key").write_bytes(b"k" * 32)
    monkeypatch.setattr(admin_accounts.settings, "admin_key_file", str(tmp_path / "another.key"))

    r = client.post("/admin/enrol", data={"code": "000000"}, follow_redirects=False)

    assert r.headers["location"] == "/admin/login"


def test_enrolment_without_an_enrol_session_goes_tosign_in(client, ada):
    assert client.get("/admin/enrol", follow_redirects=False).headers["location"] == "/admin/login"
    r = client.post("/admin/enrol", data={"code": "123456"}, follow_redirects=False)
    assert r.headers["location"] == "/admin/login"


# ---------------------------------------------------------------- signing in after enrolment


def test_an_enrolled_account_signs_in_with_its_code(client, ada, clock):
    totp = enrol(client, clock)[0]
    client.cookies.clear()
    clock.tick()

    r = sign_in(client, code=totp.at(clock.now))

    assert (r.status_code, r.headers["location"]) == (303, "/admin")
    assert client.get("/admin/users").status_code == 200


def test_an_enrolled_account_without_a_code_is_refused(client, ada, clock):
    enrol(client, clock)[0]
    client.cookies.clear()

    assert sign_in(client).status_code == 401


def test_a_code_works_once_also_after_a_restart(client, ada, clock):
    totp = enrol(client, clock)[0]
    clock.tick()
    code = totp.at(clock.now)
    client.cookies.clear()
    assert sign_in(client, code=code).status_code == 303
    # nothing about the guard lives in the process: it is the account's stored step
    client.cookies.clear()

    assert sign_in(client, code=code).status_code == 401


def test_the_enrolment_code_cannot_sign_in_again(client, ada, clock):
    totp = enrol(client, clock)[0]
    client.cookies.clear()

    assert sign_in(client, code=totp.at(clock.now)).status_code == 401


def test_two_sign_ins_with_one_code_at_once_let_one_in(client, ada, clock):
    totp = enrol(client, clock)[0]
    clock.tick()
    code = totp.at(clock.now)
    barrier = threading.Barrier(2)
    results = []

    def attempt():
        with SessionLocal() as db:
            barrier.wait()
            results.append(admin_login.check_code(db, ada["id"], code, now=clock.now))

    threads = [threading.Thread(target=attempt) for _ in range(2)]
    for thread in threads:
        thread.start()
    for thread in threads:
        thread.join(timeout=PATIENCE_S)

    assert sorted(isinstance(r, admin_login.SignIn) for r in results) == [False, True]
    assert authenticator.CodeCheck.REUSED in results


@pytest.mark.parametrize(
    "columns", [{"banned": True}, {"deletion_requested_at": utcnow()}], ids=["banned", "pending-deletion"]
)
def test_banned_and_leaving_accounts_cannotsign_in(client, ada, clock, columns):
    totp = enrol(client, clock)[0]
    with SessionLocal() as db:
        db.query(User).filter(User.id == ada["id"]).update(columns)
        db.commit()
    client.cookies.clear()
    clock.tick()

    r = sign_in(client, code=totp.at(clock.now))

    assert r.status_code == 401
    assert "Wrong username or password." in r.text


def test_a_wrong_password_is_the_same_refusal(client, ada):
    r = sign_in(client, password="not-it")
    assert r.status_code == 401
    assert "Wrong username or password." in r.text


def test_a_password_hash_is_checked_for_every_username(client, ada, monkeypatch):
    """A bcrypt check runs for a username without a role too (a decoy hash),
    so the time taken tells neither which accounts exist nor which have one."""
    checked = []
    real = admin_login.verify_password

    def spy(password, hashed):
        checked.append(hashed)
        return real(password, hashed)

    monkeypatch.setattr(admin_login, "verify_password", spy)
    for username in ("ada", "nobody"):
        checked.clear()
        sign_in(client, username=username)
        assert len(checked) == 1, username


# ---------------------------------------------------------------- sessions end


def _signed_in(client, clock) -> None:
    enrol(client, clock)[0]
    assert client.get("/admin/users").status_code == 200


def _signed_out(client) -> bool:
    return client.get("/admin/users", follow_redirects=False).status_code == 303


def test_revoking_the_role_ends_the_session(client, ada, clock, make_user):
    make_user("bob")
    grant("bob")  # so ada isn't the last admin
    _signed_in(client, clock)

    with SessionLocal() as db:
        admin_accounts.revoke(db, "ada")

    assert _signed_out(client)


def test_changing_the_role_ends_the_session(client, ada, clock, make_user):
    make_user("bob")
    grant("bob")
    _signed_in(client, clock)

    grant("ada", AdminRole.moderator)

    assert _signed_out(client)


def test_changing_the_password_ends_the_session(client, ada, clock):
    _signed_in(client, clock)

    with SessionLocal() as db:
        db.get(User, ada["id"]).password_hash = hash_password("another password!")
        db.commit()

    assert _signed_out(client)


def test_resetting_the_authenticator_ends_the_session_and_asks_to_enrol_again(client, ada, clock, capsys):
    _signed_in(client, clock)

    assert admin_cli.reset_totp_main(["ada"]) == 0
    assert "authenticator cleared" in capsys.readouterr().out

    assert _signed_out(client)
    client.cookies.clear()
    assert sign_in(client).headers["location"] == "/admin/enrol"


def test_resetting_the_authenticator_of_someone_without_a_role_is_refused(client, ada, capsys, make_user):
    make_user("bob")
    assert admin_cli.reset_totp_main(["bob"]) == 1
    assert "bob has no authenticator" in capsys.readouterr().err


# ---------------------------------------------------------------- tokens are not interchangeable


def test_an_admin_accounts_app_token_is_not_an_admin_session(client, ada):
    token = create_access_token(ada["id"])
    cookie = {"Cookie": f"{admin_session.COOKIE_NAME}={token}"}
    assert client.get("/admin/users", headers=cookie, follow_redirects=False).status_code == 303


def test_an_account_admin_session_is_not_an_app_token(client, ada, clock):
    enrol(client, clock)[0]
    session = client.cookies.get(admin_session.COOKIE_NAME)
    client.cookies.clear()

    assert client.get("/auth/me", headers={"Authorization": f"Bearer {session}"}).status_code == 401
