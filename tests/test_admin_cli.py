#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/09 23:21:23.920913
Revised: 2026/12/15 01:14:21.162247

The server-side ``admin-unban`` command (lift every ban on an IP), on the
real Postgres test schema. The role commands are in test_admin_accounts.py.
"""

import logging

import pytest

from renar_backend import admin_cli
from renar_backend.database import SessionLocal
from renar_backend.models import BannedIP, Strike


def test_unban_removes_permaban_and_strike(capsys):
    with SessionLocal() as db:
        db.add(BannedIP(ip="203.0.113.9", reason="admin login failed"))
        db.add(Strike(ip="203.0.113.9", count=3, reason="admin login failed"))
        db.add(Strike(ip="198.51.100.1", count=1, reason="other"))
        db.commit()
    assert admin_cli.unban_main(["203.0.113.9"]) == 0
    out = capsys.readouterr().out
    assert "Lifted 1 permanent ban(s) and 1 strike record(s) for 203.0.113.9" in out
    assert "systemctl restart renar-backend" in out
    with SessionLocal() as db:
        assert db.query(BannedIP).count() == 0
        assert [s.ip for s in db.query(Strike)] == ["198.51.100.1"]  # other IPs untouched


def test_unban_normalises_ipv6(capsys):
    with SessionLocal() as db:
        db.add(Strike(ip="2001:db8::1", count=1, reason="x"))
        db.commit()
    assert admin_cli.unban_main(["2001:0db8:0000::0001"]) == 0
    assert "1 strike record(s) for 2001:db8::1" in capsys.readouterr().out


def test_unban_nothing_recorded(capsys):
    assert admin_cli.unban_main(["192.0.2.5"]) == 0
    assert "192.0.2.5 has no ban or strike recorded." in capsys.readouterr().out


def test_unban_rejects_non_ip(caplog):
    with caplog.at_level(logging.ERROR, logger="renar_backend.admin_cli"):
        assert admin_cli.unban_main(["not-an-ip"]) == 2
    assert "not an IP address" in caplog.text


def test_unban_requires_argument():
    with pytest.raises(SystemExit) as exc:
        admin_cli.unban_main([])
    assert exc.value.code == 2


@pytest.mark.parametrize(
    ("command", "argv", "target"),
    [
        (admin_cli.unban_main, ["192.0.2.5"], "renar_backend.users.ip_bans.lift"),
        (admin_cli.list_main, [], "renar_backend.users.admin_accounts.listing"),
        (admin_cli.revoke_main, ["nobody"], "renar_backend.users.admin_accounts.revoke"),
    ],
)
def test_a_database_error_is_one_line_not_a_traceback(command, argv, target, monkeypatch, capsys):
    """Regression: these commands bypassed cli_support.run, so a database error printed a traceback."""
    from sqlalchemy.exc import OperationalError

    def _down(*args, **kwargs):
        raise OperationalError("SELECT 1", {}, Exception("server closed the connection"))

    monkeypatch.setattr(target, _down)
    assert command(argv) == 1
    err = capsys.readouterr().err
    assert "the database refused it" in err and "Traceback" not in err
