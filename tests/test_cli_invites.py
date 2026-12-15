#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 02:47:29.118986
Revised: 2026/12/14 03:00:18.791770

The server's invite code commands (invite_cli.py) on the real Postgres test
schema: each changes the row the admin Invite Codes page changes, a code is
printed but never logged, and deleting one asks for the code first.
"""

from datetime import UTC, datetime, timedelta

import pytest
from _cli_helpers import refusal, typed
from sqlalchemy import text
from sqlalchemy.exc import SQLAlchemyError

from renar_backend import cli_support, invite_cli
from renar_backend.database import SessionLocal
from renar_backend.models import InviteCode


def _make(**values) -> InviteCode:
    with SessionLocal() as db:
        code = InviteCode(**{"code": "opensesame", "created_by_admin": "root", "uses": 0, "revoked": False, **values})
        db.add(code)
        db.commit()
        db.refresh(code)
        return code


def _stored() -> InviteCode | None:
    with SessionLocal() as db:
        return db.query(InviteCode).one_or_none()


def test_create_prints_the_code_and_logs_only_its_id(capsys, caplog):
    with caplog.at_level("INFO"):
        assert invite_cli.create_main(["--max-uses", "5", "--expires", "2030-01-02T03:04+02:00"]) == 0
    code = _stored()
    assert (code.max_uses, code.created_by_admin) == (5, "shell")
    assert code.expires_at == datetime(2030, 1, 2, 1, 4, tzinfo=UTC)
    out = capsys.readouterr().out
    assert out.startswith(code.code) and "uses 0/5" in out and "expires 2030-01-02 01:04 UTC" in out
    assert f"admin=shell generated invite id={code.id}" in caplog.text
    assert code.code not in caplog.text


def test_create_defaults_to_unlimited_and_never(capsys):
    assert invite_cli.create_main([]) == 0
    assert (_stored().max_uses, _stored().expires_at) == (None, None)
    assert "uses 0/unlimited  expires never" in capsys.readouterr().out


@pytest.mark.parametrize(
    ("argv", "reason"),
    [
        (["--max-uses", "0"], "max_uses must be at least 1"),
        (["--max-uses", "many"], "max_uses must be a whole number"),
        (["--max-uses", "99999999999"], "max_uses must be at most 2147483647"),
        (["--expires", "next week"], "Invalid expires_at format"),
    ],
)
def test_create_refusals_make_nothing(capsys, argv, reason):
    assert invite_cli.create_main(argv) == 1
    assert refusal(capsys, "invite-create") == reason
    assert _stored() is None


def test_list_shows_every_code_or_says_there_is_none(capsys):
    assert invite_cli.list_main([]) == 0
    assert "No invite codes yet" in capsys.readouterr().out
    _make(revoked=True)
    assert invite_cli.list_main([]) == 0
    assert "opensesame" in capsys.readouterr().out


def test_revoke_and_restore(capsys):
    _make()
    assert invite_cli.revoke_main(["opensesame"]) == 0
    assert _stored().revoked is True
    assert "revoked" in capsys.readouterr().out
    assert invite_cli.restore_main(["opensesame"]) == 0
    assert _stored().revoked is False


def test_reset_uses_and_restore_expiry():
    _make(uses=3, max_uses=3, expires_at=datetime(2020, 1, 1, tzinfo=UTC))
    assert invite_cli.reset_uses_main(["opensesame"]) == 0
    assert _stored().uses == 0
    with SessionLocal() as db:
        db.query(InviteCode).update({InviteCode.uses: 2})
        db.commit()
    assert invite_cli.restore_expiry_main(["opensesame", "--expires", "2031-05-06"]) == 0
    assert (_stored().uses, _stored().expires_at) == (0, datetime(2031, 5, 6, tzinfo=UTC))
    assert invite_cli.restore_expiry_main(["opensesame"]) == 0
    assert _stored().expires_at is None


def test_restore_expiry_refuses_a_bad_date(capsys):
    _make(expires_at=datetime.now(UTC) - timedelta(days=1))
    assert invite_cli.restore_expiry_main(["opensesame", "--expires", "soon"]) == 1
    assert refusal(capsys, "invite-restore-expiry") == "Invalid expires_at format"


def test_delete_asks_for_the_code(monkeypatch, capsys):
    _make()
    typed(monkeypatch, "opensesam\n")
    assert invite_cli.delete_main(["opensesame"]) == 1
    assert capsys.readouterr().err.endswith("invite-delete: the code typed doesn't match; nothing changed\n")
    assert _stored() is not None
    typed(monkeypatch, "opensesame\n")
    assert invite_cli.delete_main(["opensesame"]) == 0
    assert _stored() is None


def test_delete_with_yes():
    _make()
    assert invite_cli.delete_main(["opensesame", "--yes"]) == 0
    assert _stored() is None


@pytest.mark.parametrize(
    ("main", "prog"),
    [
        (invite_cli.revoke_main, "invite-revoke"),
        (invite_cli.restore_main, "invite-restore"),
        (invite_cli.restore_expiry_main, "invite-restore-expiry"),
        (invite_cli.reset_uses_main, "invite-reset-uses"),
        (invite_cli.delete_main, "invite-delete"),
    ],
)
def test_an_unknown_code_is_refused(capsys, main, prog):
    assert main(["nosuchcode"]) == 1
    assert refusal(capsys, prog) == "no invite code is that one"


def test_a_database_error_is_one_refusal_line_not_a_traceback(capsys):
    def _fails(db):
        db.execute(text("SELECT * FROM no_such_table"))

    assert cli_support.run("invite-list", _fails) == 1
    said = refusal(capsys, "invite-list")
    assert said.startswith("the database refused it: ") and "no_such_table" in said
    assert said.endswith("Anything committed before that point stays.")


def test_a_command_that_commits_then_fails_does_not_claim_nothing_changed(capsys):
    """Regression: the refusal said 'nothing was changed', but an action can
    commit more than once (moderation decisions do) before the database refuses."""

    def _commits_then_fails(db):
        db.execute(text("SELECT 1"))
        db.commit()
        db.execute(text("SELECT * FROM no_such_table"))

    assert cli_support.run("invite-list", _commits_then_fails) == 1
    assert "nothing was changed" not in refusal(capsys, "invite-list")


def test_a_database_error_with_no_message_names_its_type(capsys):
    def _fails(db):
        raise SQLAlchemyError("")

    assert cli_support.run("invite-list", _fails) == 1
    assert refusal(capsys, "invite-list").startswith("the database refused it: SQLAlchemyError. ")
