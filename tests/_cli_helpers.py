#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 02:43:05.975636
Revised: 2026/12/10 02:43:05.975636

Helpers for the tests of the server's admin commands (test_cli_*.py): a
stdin that may or may not be a terminal, a fake mail server for the
moderation e-mails, and reading a command's one-line refusal.
"""

import io

from renar_backend.database import SessionLocal
from renar_backend.models import MailStatus, User
from renar_backend.moderation import decisions


class Stdin(io.StringIO):
    """What the command reads; ``tty`` says whether it is a terminal."""

    def __init__(self, text: str, *, tty: bool = False):
        super().__init__(text)
        self._tty = tty

    def isatty(self) -> bool:
        return self._tty


def typed(monkeypatch, text: str, *, tty: bool = True) -> None:
    """The operator types ``text`` (a line each) on a terminal, or pipes it."""
    monkeypatch.setattr("sys.stdin", Stdin(text, tty=tty))


def refusal(capsys, prog: str) -> str:
    """The command's refusal: exactly one stderr line naming the command."""
    err = capsys.readouterr().err
    assert err.startswith(f"{prog}: ") and err.endswith("\n") and err.count("\n") == 1, err
    return err[len(prog) + 2 : -1]


def user(username: str) -> User | None:
    with SessionLocal() as db:
        return db.query(User).filter(User.username == username).one_or_none()


def fake_mail(monkeypatch) -> list[tuple[str, str]]:
    """Fake mail server for the moderation e-mails: records (to, subject)."""
    sent = []

    def deliver(to_address, subject, html, *, text):
        sent.append((to_address, subject))
        return MailStatus.sent

    monkeypatch.setattr(decisions.mailer, "deliver", deliver)
    return sent
