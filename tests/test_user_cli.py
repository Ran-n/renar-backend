#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/06 21:49:58.686425
Revised: 2026/12/23 07:49:31.708319

The server's ``user-create`` command (user_cli.py, users/registration.py), on
the real Postgres test schema: the account it makes signs in and can be given
a role, the register form's rules still hold, and a stranger's gates
(closed registration, human check) don't apply to the operator.
"""

import io
import logging

import pytest
from conftest import PASSWORD, login, register
from sqlalchemy.exc import IntegrityError
from sqlalchemy.orm import Session

from renar_backend import admin_cli, user_cli
from renar_backend.database import SessionLocal
from renar_backend.models import ReleasedUsername, SiteSettings, User, utcnow


class _Stdin(io.StringIO):
    def __init__(self, text: str, *, tty: bool = False):
        super().__init__(text)
        self._tty = tty

    def isatty(self) -> bool:
        return self._tty


def _create(monkeypatch, *argv: str, stdin: str = f"{PASSWORD}\n") -> int:
    monkeypatch.setattr("sys.stdin", _Stdin(stdin))
    return user_cli.create_main(list(argv))


def _user(username: str) -> User | None:
    with SessionLocal() as db:
        return db.query(User).filter(User.username == username).one_or_none()


def test_created_account_signs_in_and_takes_a_role(client, monkeypatch, capsys):
    assert _create(monkeypatch, "nora", "Nora@Example.com") == 0
    assert "Created account 'nora'" in capsys.readouterr().out
    user = _user("nora")
    assert user.email == "nora@example.com"
    # the operator vouches for the address: confirmed, and shown as never proven
    assert (user.email_confirmed, user.email_confirmation_bypassed) == (True, True)
    assert user.terms_accepted_at is None
    login(client, "nora", PASSWORD)
    assert admin_cli.grant_main(["nora", "admin"]) == 0


def test_generated_password_is_printed_once_and_works(client, monkeypatch, capsys):
    assert _create(monkeypatch, "nora", "nora@example.com", "--generate-password", stdin="") == 0
    out = capsys.readouterr().out
    password = next(line.split(": ", 1)[1] for line in out.splitlines() if line.startswith("Password: "))
    assert len(password) == 24
    assert "not shown again" in out
    login(client, "nora", password)


def test_terminal_asks_twice_and_refuses_a_mismatch(monkeypatch, capsys):
    monkeypatch.setattr("sys.stdin", _Stdin("", tty=True))
    answers = iter([PASSWORD, PASSWORD + "x"])
    monkeypatch.setattr("getpass.getpass", lambda prompt: next(answers))
    assert user_cli.create_main(["nora", "nora@example.com"]) == 1
    assert "the two passwords differ" in capsys.readouterr().err
    assert _user("nora") is None


def test_terminal_password_typed_twice_is_used(client, monkeypatch):
    monkeypatch.setattr("sys.stdin", _Stdin("", tty=True))
    monkeypatch.setattr("getpass.getpass", lambda prompt: PASSWORD)
    assert user_cli.create_main(["nora", "nora@example.com"]) == 0
    login(client, "nora", PASSWORD)


@pytest.mark.parametrize(
    ("username", "email"),
    [("alice", "new@example.com"), ("newname", "ALICE@example.com")],
    ids=["username", "email"],
)
def test_taken_identity_is_refused(client, monkeypatch, capsys, username, email):
    register(client, "alice")
    assert _create(monkeypatch, username, email) == 1
    assert "already taken" in capsys.readouterr().err
    assert _user("newname") is None


def test_released_username_on_cooldown_is_refused(monkeypatch, capsys):
    with SessionLocal() as db:
        db.add(ReleasedUsername(username="gone", released_at=utcnow()))
        db.commit()
    assert _create(monkeypatch, "gone", "gone@example.com") == 1
    assert "already taken" in capsys.readouterr().err


@pytest.mark.parametrize(
    ("argv", "stdin", "field"),
    [
        (("ab", "ab@example.com"), f"{PASSWORD}\n", "username"),
        (("a@b", "ab@example.com"), f"{PASSWORD}\n", "username"),
        (("nora", "not-an-email"), f"{PASSWORD}\n", "email"),
        (("nora", "nora@example.com"), "short\n", "password"),
        (("nora", "nora@example.com"), "é" * 40 + "\n", "password"),  # over bcrypt's 72 bytes
    ],
    ids=["short-username", "email-shaped-username", "bad-email", "short-password", "too-long-for-bcrypt"],
)
def test_details_the_form_refuses_are_refused(monkeypatch, capsys, argv, stdin, field):
    assert _create(monkeypatch, *argv, stdin=stdin) == 1
    err = capsys.readouterr().err
    assert err.startswith(f"user-create: {field}")
    assert len(err.strip().splitlines()) == 1
    assert _user(argv[0]) is None


def test_closed_registration_does_not_stop_the_operator(client, monkeypatch):
    with SessionLocal() as db:
        db.query(SiteSettings).update({SiteSettings.registration_open: False})
        db.commit()
    assert _create(monkeypatch, "nora", "nora@example.com") == 0
    login(client, "nora", PASSWORD)


def test_missing_arguments_exit_2():
    with pytest.raises(SystemExit) as exc:
        user_cli.create_main(["nora"])
    assert exc.value.code == 2


def test_a_name_taken_after_the_check_is_refused_not_crashed(client, monkeypatch, capsys):
    # another request commits the same name between the check and the insert
    register(client, "alice")
    monkeypatch.setattr("renar_backend.users.registration.identity_taken", lambda *_: False)
    assert _create(monkeypatch, "alice", "other@example.com") == 1
    assert capsys.readouterr().err == "user-create: username or email already taken\n"


def test_a_database_error_that_is_not_a_duplicate_is_logged_and_refused(monkeypatch, caplog, capsys):
    """Regression: every IntegrityError from the insert was reported as a taken
    name. Only a duplicate on the username or e-mail index is; anything else is
    logged, and the command ends on one refusal line (cli_support.run), never a
    traceback."""
    monkeypatch.setattr("renar_backend.users.registration.identity_taken", lambda *_: False)

    def refuse(self):
        raise IntegrityError("INSERT", {}, Exception("some other constraint"))

    monkeypatch.setattr(Session, "commit", refuse)
    with caplog.at_level(logging.ERROR):
        assert _create(monkeypatch, "nora", "nora@example.com") == 1
    assert "not a duplicate" in caplog.text
    assert capsys.readouterr().err.startswith("user-create: the database refused it: ")


def test_entry_point_exits_with_the_command_result(monkeypatch):
    monkeypatch.setattr("sys.argv", ["user-create", "--help"])
    with pytest.raises(SystemExit) as exc:
        user_cli.create()
    assert exc.value.code == 0
