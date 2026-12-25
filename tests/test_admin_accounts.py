#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/30 21:49:38.276483
Revised: 2026/12/26 00:42:09.510853

Admin roles on renar accounts (users/admin_accounts.py and the admin-grant,
admin-revoke and admin-list commands): each change and each refusal, the
cascade on account deletion, and the rule that one admin always remains,
also when two revokes race.
"""

import threading

import pytest
from _waits import PATIENCE_S
from conftest import PASSWORD, hard_delete

from renar_backend import admin_cli
from renar_backend.config import settings
from renar_backend.database import SessionLocal
from renar_backend.models import AdminAccount, AdminRole, User, UserAuthenticator, utcnow
from renar_backend.users import admin_accounts, admin_crypto
from renar_backend.users.admin_accounts import AdminAccountError


def _role(username: str) -> str | None:
    with SessionLocal() as db:
        user = db.query(User).filter(User.username == username).one()
        account = db.get(AdminAccount, user.id)
        return account.role if account else None


def _grant(username: str, role: AdminRole) -> str:
    with SessionLocal() as db:
        return admin_accounts.grant(db, username, role)


def _revoke(username: str) -> str:
    with SessionLocal() as db:
        return admin_accounts.revoke(db, username)


def _set(username: str, **columns) -> None:
    with SessionLocal() as db:
        db.query(User).filter(User.username == username).update(columns)
        db.commit()


# ---------------------------------------------------------------- grant / revoke


def test_grant_gives_the_role(alice):
    assert _grant("alice", AdminRole.admin) == "alice: granted admin"
    assert _role("alice") == "admin"


def test_granting_the_same_role_again_says_so(alice):
    _grant("alice", AdminRole.moderator)

    assert _grant("alice", AdminRole.moderator) == "alice already has the moderator role"
    assert _role("alice") == "moderator"


def test_granting_the_other_role_changes_it(alice, bob):
    _grant("alice", AdminRole.admin)
    _grant("bob", AdminRole.moderator)

    assert _grant("bob", AdminRole.admin) == "bob: changed moderator to admin"
    assert _grant("alice", AdminRole.moderator) == "alice: changed admin to moderator"
    assert (_role("alice"), _role("bob")) == ("moderator", "admin")


@pytest.mark.parametrize(
    ("columns", "reason"),
    [({"banned": True}, "alice is banned"), ({"deletion_requested_at": utcnow()}, "alice is pending deletion")],
)
def test_grant_refuses_banned_and_leaving_accounts(alice, columns, reason):
    _set("alice", **columns)

    with pytest.raises(AdminAccountError, match=reason):
        _grant("alice", AdminRole.admin)
    assert _role("alice") is None


def test_unknown_usernames_are_refused(alice):
    with pytest.raises(AdminAccountError, match="no account is called 'nobody'"):
        _grant("nobody", AdminRole.admin)
    with pytest.raises(AdminAccountError, match="no account is called 'nobody'"):
        _revoke("nobody")


def test_revoke_takes_the_role_away(alice, bob):
    _grant("alice", AdminRole.admin)
    _grant("bob", AdminRole.moderator)

    assert _revoke("bob") == "bob: revoked moderator"
    assert _role("bob") is None


def test_revoking_someone_without_a_role_is_refused(alice):
    with pytest.raises(AdminAccountError, match="alice has no admin role"):
        _revoke("alice")


def test_the_last_admin_cannot_be_revoked_or_demoted(alice, bob):
    _grant("alice", AdminRole.admin)
    _grant("bob", AdminRole.moderator)

    with pytest.raises(AdminAccountError, match="last admin"):
        _revoke("alice")
    with pytest.raises(AdminAccountError, match="last admin"):
        _grant("alice", AdminRole.moderator)
    assert _role("alice") == "admin"


def test_a_banned_admin_does_not_count_as_one_that_is_left(alice, bob):
    _grant("alice", AdminRole.admin)
    _grant("bob", AdminRole.admin)
    with SessionLocal() as db:
        db.get(User, bob[0]["id"]).banned = True
        db.commit()

    for change in (lambda: _revoke("alice"), lambda: _grant("alice", AdminRole.moderator)):
        with pytest.raises(AdminAccountError, match="last admin"):
            change()
    _revoke("bob")
    assert (_role("alice"), _role("bob")) == ("admin", None)


def test_one_of_two_admins_can_be_revoked(alice, bob):
    _grant("alice", AdminRole.admin)
    _grant("bob", AdminRole.admin)

    _revoke("alice")

    assert (_role("alice"), _role("bob")) == (None, "admin")


def test_two_concurrent_revokes_of_the_last_two_admins_leave_one(alice, bob):
    """Each revoke locks the admin rows before counting, so the second waits
    for the first and then sees a single admin left."""
    _grant("alice", AdminRole.admin)
    _grant("bob", AdminRole.admin)
    barrier = threading.Barrier(2)
    outcomes: dict[str, str] = {}

    def revoke(username: str) -> None:
        with SessionLocal() as db:
            barrier.wait()
            try:
                outcomes[username] = admin_accounts.revoke(db, username)
            except AdminAccountError as exc:
                outcomes[username] = f"refused: {exc}"

    threads = [threading.Thread(target=revoke, args=(name,)) for name in ("alice", "bob")]
    for thread in threads:
        thread.start()
    for thread in threads:
        thread.join(timeout=PATIENCE_S)

    refused = [name for name, outcome in outcomes.items() if outcome.startswith("refused")]
    assert len(outcomes) == 2 and len(refused) == 1
    assert _role(refused[0]) == "admin"


def test_listing_shows_admins_first_then_by_name(make_user):
    for name in ("carol", "bob", "alice"):
        make_user(name)
    _grant("carol", AdminRole.admin)
    _grant("alice", AdminRole.moderator)
    _grant("bob", AdminRole.admin)

    with SessionLocal() as db:
        rows = admin_accounts.listing(db)

    assert [(r.username, r.role) for r in rows] == [("bob", "admin"), ("carol", "admin"), ("alice", "moderator")]


# ---------------------------------------------------------------- account deletion


def test_deleting_an_account_deletes_its_role(alice, bob):
    user, _ = bob
    _grant("alice", AdminRole.admin)
    _grant("bob", AdminRole.moderator)

    hard_delete(user["id"])

    with SessionLocal() as db:
        assert db.get(AdminAccount, user["id"]) is None


def test_the_last_admin_cannot_be_purged(alice):
    user, _ = alice
    _grant("alice", AdminRole.admin)

    with pytest.raises(AdminAccountError, match="grant another admin first"):
        hard_delete(user["id"])
    assert _role("alice") == "admin"


def test_the_last_admin_cannot_ask_to_delete_the_account(client, alice):
    _, headers = alice
    _grant("alice", AdminRole.admin)

    r = client.delete("/auth/me", headers=headers)

    assert r.status_code == 409
    assert "grant another admin first" in r.json()["detail"]
    with SessionLocal() as db:
        assert db.query(User).filter(User.username == "alice").one().deletion_requested_at is None


def test_an_admin_with_another_admin_can_ask_to_delete_the_account(client, alice, bob):
    _, headers = alice
    _grant("alice", AdminRole.admin)
    _grant("bob", AdminRole.admin)

    assert client.delete("/auth/me", headers=headers).status_code == 204


def test_the_web_deletion_page_refuses_the_last_admin(client, alice):
    _grant("alice", AdminRole.admin)

    r = client.post("/auth/account-deletion", data={"username": "alice", "password": PASSWORD})

    assert "grant another admin first" in r.text


def test_the_panel_refuses_to_delete_the_last_admin(client, admin_enabled):
    """The suite's signed-in ``root`` is the only admin: deleting it is refused."""
    with SessionLocal() as db:
        root_id = db.query(User.id).filter(User.username == "root").scalar()

    r = client.post(f"{settings.admin_path}/users/{root_id}/delete", headers=admin_enabled)

    assert r.status_code == 409
    with SessionLocal() as db:
        assert db.get(AdminAccount, root_id) is not None


# ---------------------------------------------------------------- key


def test_the_key_is_created_on_first_use(tmp_path, monkeypatch):
    path = tmp_path / "admin.key"
    monkeypatch.setattr(admin_accounts.settings, "admin_key_file", str(path))

    with SessionLocal() as db:
        key = admin_accounts.secret_key(db)

    assert path.read_bytes() == key


def test_a_lost_key_with_sealed_secrets_is_an_error(alice, tmp_path, monkeypatch):
    user, _ = alice
    _grant("alice", AdminRole.admin)
    with SessionLocal() as db:
        db.add(UserAuthenticator(user_id=user["id"], secret_enc=b"sealed"))
        db.commit()
    monkeypatch.setattr(admin_accounts.settings, "admin_key_file", str(tmp_path / "gone.key"))

    with SessionLocal() as db, pytest.raises(admin_crypto.AdminKeyError, match="gone.key"):
        admin_accounts.secret_key(db)


# ---------------------------------------------------------------- commands


def test_admin_grant_command(alice, capsys):
    assert admin_cli.grant_main(["alice", "admin"]) == 0

    assert capsys.readouterr().out == "alice: granted admin\n"
    assert _role("alice") == "admin"


def test_admin_grant_command_refusal_exits_1(alice, capsys):
    assert admin_cli.grant_main(["nobody", "admin"]) == 1

    assert capsys.readouterr().err == "admin-grant: no account is called 'nobody'\n"


def test_admin_grant_command_rejects_an_unknown_role(alice):
    with pytest.raises(SystemExit) as exc:
        admin_cli.grant_main(["alice", "owner"])
    assert exc.value.code == 2


def test_admin_revoke_command(alice, bob, capsys):
    _grant("alice", AdminRole.admin)
    _grant("bob", AdminRole.moderator)

    assert admin_cli.revoke_main(["bob"]) == 0
    assert capsys.readouterr().out == "bob: revoked moderator\n"
    assert admin_cli.revoke_main(["alice"]) == 1
    assert "last admin" in capsys.readouterr().err


def test_admin_list_command(alice, bob, capsys):
    _grant("alice", AdminRole.admin)
    _grant("bob", AdminRole.moderator)

    assert admin_cli.list_main([]) == 0

    lines = capsys.readouterr().out.splitlines()
    assert lines[0].startswith("alice  admin      since ")
    assert lines[1].startswith("bob    moderator  since ")


def test_admin_list_command_with_nobody(capsys):
    assert admin_cli.list_main([]) == 0
    assert "No account has an admin role" in capsys.readouterr().out


@pytest.mark.parametrize("entry", ["grant", "revoke", "list_admins"])
def test_entry_points_exit_with_the_command_result(monkeypatch, entry):
    monkeypatch.setattr("sys.argv", ["cmd", "--help"])
    with pytest.raises(SystemExit) as exc:
        getattr(admin_cli, entry)()
    assert exc.value.code == 0
