#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 02:43:48.671344
Revised: 2026/12/22 17:53:28.680320

The server's account commands (user_cli.py) on the real
Postgres test schema: each changes the rows its admin panel button changes,
each refusal is one stderr line and exit 1, and a destructive one asks for
the username first. The badge commands are in test_cli_user_status.py.
"""

import pytest
from _cli_helpers import fake_mail, refusal, typed, user
from conftest import PASSWORD, login

from renar_backend import user_cli
from renar_backend.database import SessionLocal
from renar_backend.models import MailStatus, ModerationAction, ModerationDecision, User, utcnow

NEW_PASSWORD = "a-new-long-password"


def _decision() -> ModerationDecision:
    with SessionLocal() as db:
        return db.query(ModerationDecision).one()


def _set(username: str, **values) -> None:
    with SessionLocal() as db:
        db.query(User).filter(User.username == username).update(values)
        db.commit()


# ---------- user-password ----------


def test_password_from_stdin_signs_in_and_logs_no_secret(client, alice, monkeypatch, capsys, caplog):
    typed(monkeypatch, f"{NEW_PASSWORD}\n", tty=False)
    with caplog.at_level("INFO"):
        assert user_cli.password_main(["alice"]) == 0
    assert "Set a new password for 'alice'" in capsys.readouterr().out
    assert user("alice").password_changed_at is not None
    login(client, "alice", NEW_PASSWORD)
    assert f"admin=shell reset password for user id={alice[0]['id']}" in caplog.text
    assert NEW_PASSWORD not in caplog.text and "alice@example.com" not in caplog.text


def test_generated_password_is_shown_once_and_works(client, alice, monkeypatch, capsys):
    typed(monkeypatch, "", tty=False)
    assert user_cli.password_main(["Alice", "--generate-password"]) == 0
    out = capsys.readouterr().out
    password = next(line.split(": ", 1)[1] for line in out.splitlines() if line.startswith("Password: "))
    login(client, "alice", password)


def test_password_typed_twice_differently_changes_nothing(client, alice, monkeypatch, capsys):
    typed(monkeypatch, "")
    answers = iter([NEW_PASSWORD, NEW_PASSWORD + "x"])
    monkeypatch.setattr("getpass.getpass", lambda prompt: next(answers))
    assert user_cli.password_main(["alice"]) == 1
    assert refusal(capsys, "user-password") == "the two passwords differ"
    login(client, "alice", PASSWORD)


@pytest.mark.parametrize(
    ("argv", "stdin", "reason"),
    [
        (["alice"], "short\n", "Password must be 8-72 characters"),
        (["nobody"], f"{NEW_PASSWORD}\n", "no account is called 'nobody'"),
    ],
    ids=["too-short", "unknown-user"],
)
def test_password_refusals(client, alice, monkeypatch, capsys, argv, stdin, reason):
    typed(monkeypatch, stdin, tty=False)
    assert user_cli.password_main(argv) == 1
    assert refusal(capsys, "user-password") == reason
    login(client, "alice", PASSWORD)


# ---------- user-edit ----------


def test_edit_renames_and_readdresses_without_a_decision(alice, capsys):
    assert user_cli.edit_main(["alice", "--username", "alicia", "--email", "New@Example.com"]) == 0
    assert "is now 'alicia' <new@example.com>" in capsys.readouterr().out
    assert user("alicia").email == "new@example.com"
    with SessionLocal() as db:
        assert db.query(ModerationDecision).count() == 0


def test_edit_as_a_measure_records_and_mails_the_decision(alice, monkeypatch):
    sent = fake_mail(monkeypatch)
    assert user_cli.edit_main(["alice", "--username", "renamed", "--reason", "harassment"]) == 0
    d = _decision()
    assert (d.action, d.moderator, d.username) == (ModerationAction.username_reset, "shell", "alice")
    assert d.email_status is MailStatus.sent  # sent before the command returned
    assert sent and sent[0][0] == "alice@example.com"


@pytest.mark.parametrize(
    ("argv", "reason"),
    [
        (["alice", "--email", "nope"], "Invalid email address"),
        (["alice", "--username", "bob"], "Username already taken"),
        (["alice", "--username", "a@b"], "Username must not contain @"),
    ],
    ids=["bad-email", "taken-name", "email-shaped-name"],
)
def test_edit_refusals_change_nothing(alice, bob, capsys, argv, reason):
    assert user_cli.edit_main(argv) == 1
    assert refusal(capsys, "user-edit") == reason
    assert user("alice").email == "alice@example.com"


def test_edit_needs_something_to_change():
    with pytest.raises(SystemExit) as exc:
        user_cli.edit_main(["alice"])
    assert exc.value.code == 2


# ---------- user-delete ----------


def test_delete_with_yes_deletes_the_account(alice, capsys, caplog):
    with caplog.at_level("INFO"):
        assert user_cli.delete_main(["alice", "--yes"]) == 0
    assert f"Deleted account 'alice' (id {alice[0]['id']})" in capsys.readouterr().out
    assert user("alice") is None
    assert f"admin=shell deleted user id={alice[0]['id']}" in caplog.text


def test_delete_asks_for_the_username_on_a_terminal(alice, monkeypatch, capsys):
    typed(monkeypatch, "alice\n")
    assert user_cli.delete_main(["ALICE"]) == 0
    assert "Type the username to confirm" in capsys.readouterr().err
    assert user("alice") is None


@pytest.mark.parametrize(
    ("stdin", "tty", "reason"),
    [
        ("alicia\n", True, "the username typed doesn't match; nothing changed"),
        ("alice\n", False, "no terminal to confirm on; add --yes to run it from a script"),
    ],
    ids=["wrong-answer", "no-terminal"],
)
def test_delete_unconfirmed_changes_nothing(alice, monkeypatch, capsys, stdin, tty, reason):
    typed(monkeypatch, stdin, tty=tty)
    assert user_cli.delete_main(["alice", "--reason", "spam"]) == 1
    assert capsys.readouterr().err.endswith(f"user-delete: {reason}\n")  # after the prompt, if any
    assert user("alice") is not None
    with SessionLocal() as db:
        assert db.query(ModerationDecision).count() == 0


def test_delete_as_a_measure_records_the_closure(alice, monkeypatch):
    fake_mail(monkeypatch)
    assert user_cli.delete_main(["alice", "--yes", "--reason", "spam", "--details", "bulk accounts"]) == 0
    d = _decision()
    assert (d.action, d.moderator, d.note) == (ModerationAction.account_closed, "shell", "bulk accounts")
    assert user("alice") is None


def test_delete_refuses_the_last_admin(admin_enabled, capsys):
    assert user_cli.delete_main(["root", "--yes"]) == 1
    assert "it is the last admin account" in refusal(capsys, "user-delete")
    assert user("root") is not None


# ---------- user-cancel-deletion, user-reset-onboarding ----------


def test_cancel_deletion_clears_the_request(alice, capsys):
    _set("alice", deletion_requested_at=utcnow())
    assert user_cli.cancel_deletion_main(["alice"]) == 0
    assert "no longer to be deleted" in capsys.readouterr().out
    assert user("alice").deletion_requested_at is None


def test_reset_onboarding_shows_the_welcome_again(alice):
    _set("alice", has_seen_welcome=True)
    assert user_cli.reset_onboarding_main(["alice"]) == 0
    assert user("alice").has_seen_welcome is False


@pytest.mark.parametrize(
    ("main", "prog"),
    [
        (user_cli.cancel_deletion_main, "user-cancel-deletion"),
        (user_cli.reset_onboarding_main, "user-reset-onboarding"),
        (user_cli.edit_main, "user-edit"),
    ],
)
def test_an_unknown_username_is_refused(capsys, main, prog):
    argv = ["nobody", "--email", "x@example.com"] if prog == "user-edit" else ["nobody"]
    assert main(argv) == 1
    assert refusal(capsys, prog) == "no account is called 'nobody'"


# ---------- user-list ----------


def _library_entry(username: str) -> None:
    from _correction_helpers import make_entry, make_show

    with SessionLocal() as db:
        make_entry(db, db.query(User).filter(User.username == username).one(), make_show(db, "Show", 30, episodes=[30]))
        db.commit()


def test_list_shows_every_account_with_its_activity_and_role(client, alice, bob, ada, capsys):
    _library_entry("alice")
    _set("bob", banned=True, email_confirmed=False)
    assert user_cli.list_main([]) == 0
    lines = capsys.readouterr().out.splitlines()
    assert lines[0].split()[:3] == ["id", "username", "created"]
    rows = {line.split()[1]: line for line in lines[1:]}
    assert set(rows) == {"alice", "bob", "ada"}
    assert rows["alice"].split()[4] == "1"  # one title in the library
    assert rows["bob"].endswith("unconfirmed banned")
    assert rows["ada"].endswith("admin")


def test_list_unused_leaves_out_accounts_holding_data_or_a_role(client, alice, bob, ada, capsys):
    _library_entry("alice")
    assert user_cli.list_main(["--unused"]) == 0
    names = [line.split()[1] for line in capsys.readouterr().out.splitlines()[1:]]
    assert names == ["bob"]


def test_list_unused_with_none_says_so(client, ada, capsys):
    assert user_cli.list_main(["--unused"]) == 0
    assert capsys.readouterr().out.strip() == "No unused account."


def test_list_database_error_is_one_line(client, monkeypatch, capsys):
    from sqlalchemy.exc import OperationalError

    def _down(*args, **kwargs):
        raise OperationalError("SELECT 1", {}, Exception("server closed the connection"))

    monkeypatch.setattr("renar_backend.users.account_listing.listing", _down)
    assert user_cli.list_main([]) == 1
    assert "server closed the connection" in refusal(capsys, "user-list")
