#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/23 13:07:54.961964
Revised: 2026/12/23 13:58:21.457385

The closed-test tester perks (users/testers.py) through the real sign-up, address
change and server commands: only a proved address on the list gives lifetime
premium and the mark, once, and the mark shows on every public payload.
"""

import pytest
from _cli_helpers import refusal, user
from conftest import PASSWORD, login
from sqlalchemy.exc import IntegrityError

from renar_backend import models, tester_cli
from renar_backend.database import SessionLocal
from renar_backend.models import User
from renar_backend.users import email_confirmation as ec
from renar_backend.users import testers
from renar_backend.users.account_admin import PREMIUM_FOREVER

_CODE = "424242"


@pytest.fixture(autouse=True)
def _known_code(monkeypatch):
    monkeypatch.setattr(ec, "generate_code", lambda: _CODE)


def _sign_up(client, username: str, email: str) -> None:
    form = {"accepts_terms": True, "username": username, "email": email, "password": PASSWORD}
    assert client.post("/auth/register", json=form).status_code == 201


def _confirm(client, username: str) -> None:
    body = {"username": username, "password": PASSWORD, "code": _CODE}
    r = client.post("/auth/confirm-email", json=body)
    assert r.status_code == 200, r.text


def _set(username: str, **values) -> None:
    with SessionLocal() as db:
        db.query(User).filter(User.username == username).update(values)
        db.commit()


def _waiting() -> list[str]:
    with SessionLocal() as db:
        return [row.email for row in testers.waiting(db)]


def _has_perks(username: str) -> bool:
    account = user(username)
    assert account.is_tester == (account.premium_until == PREMIUM_FOREVER)
    return account.is_tester


# ---------- the sign-up ----------


def test_a_listed_address_gets_the_perks_when_its_code_is_confirmed(client):
    assert tester_cli.add_main([" Ada@Example.com"]) == 0
    _sign_up(client, "ada", "ada@example.com")
    assert not _has_perks("ada"), "typing the address proves nothing"
    _confirm(client, "ada")
    assert _has_perks("ada")
    assert _waiting() == []


def test_an_address_not_on_the_list_gets_nothing(client):
    tester_cli.add_main(["ada@example.com"])
    _sign_up(client, "bea", "bea@example.com")
    _confirm(client, "bea")
    assert not _has_perks("bea")
    assert _waiting() == ["ada@example.com"]


def test_moving_an_account_to_a_listed_address_gives_the_perks(client, alice):
    tester_cli.add_main(["new@example.com"])
    headers = alice[1]
    assert client.patch("/auth/profile", json={"email": "new@example.com"}, headers=headers).status_code == 200
    _confirm(client, "alice")  # the old address allows it
    assert not _has_perks("alice")
    _confirm(client, "alice")  # the new one proves itself
    assert _has_perks("alice")


def test_an_address_gives_the_perks_only_once(client):
    tester_cli.add_main(["ada@example.com"])
    _sign_up(client, "ada", "ada@example.com")
    _confirm(client, "ada")
    _set("ada", email="moved@example.com")
    _sign_up(client, "eve", "ada@example.com")
    _confirm(client, "eve")
    assert not _has_perks("eve")


# ---------- the commands ----------


def test_adding_an_address_already_proved_gives_the_perks_at_once(client, alice, capsys):
    assert tester_cli.add_main(["alice@example.com", "later@example.com"]) == 0
    assert _has_perks("alice")
    assert _waiting() == ["later@example.com"]
    since = user("alice").tester_since
    assert tester_cli.add_main(["alice@example.com"]) == 0
    assert user("alice").tester_since == since
    out = capsys.readouterr().out
    assert "alice@example.com: has the tester perks now" in out
    assert "later@example.com: waiting for its account" in out
    assert "alice@example.com: had the tester perks already" in out


def test_an_address_waved_through_without_a_code_keeps_waiting(client, alice):
    _set("alice", email_confirmation_bypassed=True)
    tester_cli.add_main(["alice@example.com"])
    assert not _has_perks("alice")
    assert _waiting() == ["alice@example.com"]


def test_one_bad_address_adds_none(client, capsys):
    assert tester_cli.add_main(["ada@example.com", "not-an-address"]) == 1
    assert refusal(capsys, "tester-add") == "'not-an-address' is not an e-mail address; nothing changed"
    assert _waiting() == []


def test_no_address_reaches_the_log(client, alice, caplog):
    caplog.set_level("DEBUG", logger="renar_backend")
    tester_cli.add_main(["alice@example.com", "later@example.com"])
    tester_cli.remove_main(["later@example.com"])
    assert "perks given to user id=" in caplog.text
    assert "example.com" not in caplog.text


def test_the_list_shows_testers_then_waiting_addresses(client, alice, capsys):
    assert tester_cli.list_main([]) == 0
    assert "No testers yet" in capsys.readouterr().out
    tester_cli.add_main(["alice@example.com", "later@example.com"])
    capsys.readouterr()
    assert tester_cli.list_main([]) == 0
    first, second = capsys.readouterr().out.splitlines()
    assert first.startswith("alice@example.com  alice  since ")
    assert second.startswith("later@example.com  waiting since ")


def test_removing_takes_the_mark_and_leaves_premium(client, alice, capsys):
    tester_cli.add_main(["alice@example.com", "later@example.com"])
    assert tester_cli.remove_main(["later@example.com"]) == 0
    assert _waiting() == []
    assert tester_cli.remove_main(["Alice@example.com"]) == 0
    assert (user("alice").is_tester, user("alice").is_premium) == (False, True)
    capsys.readouterr()
    assert tester_cli.remove_main(["alice@example.com"]) == 1
    assert refusal(capsys, "tester-remove") == "no tester has that address"


# ---------- where the mark shows ----------


def test_the_mark_shows_to_the_owner_and_to_others_and_outlives_premium(client, alice, bob):
    tester_cli.add_main(["alice@example.com"])
    _set("alice", premium_until=None)
    mine = client.get("/auth/me", headers=alice[1]).json()
    seen = client.get(f"/users/{alice[0]['id']}", headers=bob[1]).json()
    other = client.get(f"/users/{bob[0]['id']}", headers=alice[1]).json()
    assert (mine["is_tester"], seen["is_tester"], other["is_tester"]) == (True, True, False)
    assert seen["badge"] is None


def test_the_mark_shows_beside_a_comment(client, alice, bob):
    tester_cli.add_main(["alice@example.com"])
    thread = {"media_type": "film", "title": "Heat"}
    for headers in (alice[1], bob[1]):
        assert client.post("/comments", json={**thread, "text": "hi"}, headers=headers).status_code == 201
    listed = client.get("/comments", params=thread, headers=bob[1]).json()
    comments = listed if isinstance(listed, list) else listed["comments"]
    assert {c["username"]: c["is_tester"] for c in comments} == {"alice": True, "bob": False}


def test_the_admin_panel_names_a_tester(client, admin_enabled, alice, bob):
    tester_cli.add_main(["alice@example.com"])
    shown = [client.get(f"/admin/users/{who[0]['id']}", headers=admin_enabled).text for who in (alice, bob)]
    assert [">tester</span>" in page for page in shown] == [True, False]


def test_signing_in_still_works_for_a_tester(client, alice):
    tester_cli.add_main(["alice@example.com"])
    assert login(client, "alice")


def test_the_database_refuses_an_address_not_normalized(client):
    with SessionLocal() as db:
        db.add(models.TesterInvite(email="Ada@example.com"))
        with pytest.raises(IntegrityError, match="ck_tester_invites_email_normalized"):
            db.commit()
