#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 02:43:48.700663
Revised: 2026/12/10 02:43:48.700663

The server's badge commands (user_status_cli.py) on the real Postgres test
schema: the verified badge and premium time change as on the admin panel's
user page, and each refusal is one stderr line and exit 1.
"""

from datetime import date, timedelta

import pytest
from _cli_helpers import refusal, user

from renar_backend import user_status_cli
from renar_backend.database import SessionLocal
from renar_backend.models import User, utcnow
from renar_backend.users.account_admin import PREMIUM_FOREVER


def _set(username: str, **values) -> None:
    with SessionLocal() as db:
        db.query(User).filter(User.username == username).update(values)
        db.commit()


@pytest.mark.parametrize(
    ("main", "prog"),
    [
        (user_status_cli.verify_main, "user-verify"),
        (user_status_cli.unverify_main, "user-unverify"),
        (user_status_cli.verify_deny_main, "user-verify-deny"),
    ],
)
def test_an_unknown_username_is_refused(capsys, main, prog):
    assert main(["nobody"]) == 1
    assert refusal(capsys, prog) == "no account is called 'nobody'"


# ---------- badges ----------


def test_verify_unverify_and_deny(alice, capsys):
    _set("alice", verification_requested=True)
    assert user_status_cli.verify_main(["alice"]) == 0
    assert (user("alice").verified, user("alice").verification_requested) == (True, False)
    assert user_status_cli.unverify_main(["alice"]) == 0
    assert user("alice").verified is False
    _set("alice", verification_requested=True)
    assert user_status_cli.verify_deny_main(["alice"]) == 0
    assert (user("alice").verified, user("alice").verification_requested) == (False, False)
    assert "Turned down the verification request of 'alice'" in capsys.readouterr().out


def test_premium_days_until_forever_and_revoke(alice, capsys):
    assert user_status_cli.premium_main(["alice", "--days", "30"]) == 0
    assert user("alice").premium_until > utcnow() + timedelta(days=29)
    future = date.today() + timedelta(days=90)
    assert user_status_cli.premium_main(["alice", "--until", future.isoformat()]) == 0
    assert user("alice").premium_until.date() == future
    assert user_status_cli.premium_main(["alice", "--forever"]) == 0
    assert user("alice").premium_until == PREMIUM_FOREVER
    assert "has premium forever" in capsys.readouterr().out
    assert user_status_cli.premium_main(["alice", "--revoke"]) == 0
    assert user("alice").premium_until is None


def test_premium_days_print_the_new_end(alice, capsys):
    assert user_status_cli.premium_main(["alice", "--days", "1"]) == 0
    assert "has premium until " in capsys.readouterr().out


@pytest.mark.parametrize(
    ("grant", "reason"),
    [
        (["--days", "0"], "days must be at least 1"),
        (["--until", "2000-01-01"], "until_date must be in the future"),
    ],
    ids=["no-days", "past-date"],
)
def test_premium_refusals_change_nothing(alice, capsys, grant, reason):
    assert user_status_cli.premium_main(["alice", *grant]) == 1
    assert refusal(capsys, "user-premium") == reason
    assert user("alice").premium_until is None


@pytest.mark.parametrize("argv", [["alice"], ["alice", "--days", "1", "--forever"], ["alice", "--until", "soon"]])
def test_premium_usage_errors_exit_2(argv):
    with pytest.raises(SystemExit) as exc:
        user_status_cli.premium_main(argv)
    assert exc.value.code == 2
