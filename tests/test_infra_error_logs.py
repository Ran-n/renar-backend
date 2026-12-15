#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 04:36:22.140319
Revised: 2026/12/14 04:38:44.343310

Every except in the admin command runner and the version lookup logs through
its named logger: a refused command, a refused database write (by constraint
name, never the error's DETAIL line) and a missing installed distribution.
"""

import argparse
import logging
from importlib.metadata import PackageNotFoundError
from types import SimpleNamespace

from sqlalchemy.exc import IntegrityError

from renar_backend import admin_cli, backend_version, cli_support
from renar_backend.refusal import ActionRefused
from renar_backend.users.admin_accounts import AdminAccountError

_SECRET_VALUE = "secret-value@example.com"


class _FakeOrig(Exception):
    sqlstate = "23505"

    def __init__(self):
        super().__init__(f"duplicate key value\nDETAIL: Key (email)=({_SECRET_VALUE}) already exists.")
        self.diag = SimpleNamespace(constraint_name="uq_users_username_key")


def test_a_missing_distribution_falls_back_to_pyproject_and_says_so(monkeypatch, caplog):
    def _not_installed(name):
        raise PackageNotFoundError(name)

    monkeypatch.setattr(backend_version, "_pkg_version", _not_installed)

    with caplog.at_level(logging.DEBUG, logger=backend_version._log.name):
        version = backend_version.backend_version()

    assert version != "unknown"
    assert "renar-backend is not installed" in caplog.text


def test_a_refused_command_is_logged_and_still_answers_on_stderr(capsys, caplog):
    def refuse(db):
        raise ActionRefused(404, "no account is called 'ghost'")

    with caplog.at_level(logging.DEBUG, logger=cli_support._log.name):
        assert cli_support.run("user-status", refuse) == 1

    assert "user-status: no account is called 'ghost'" in capsys.readouterr().err
    assert "command refused: no account is called 'ghost'" in caplog.text


def test_a_refused_database_write_is_logged_by_constraint_name(capsys, caplog):
    def refuse(db):
        raise IntegrityError("INSERT INTO users (email) VALUES (%(email)s)", {"email": _SECRET_VALUE}, _FakeOrig())

    with caplog.at_level(logging.DEBUG, logger=cli_support._log.name):
        assert cli_support.run("user-create", refuse) == 1

    assert "the database refused it" in capsys.readouterr().err
    assert "sqlstate 23505, constraint uq_users_username_key" in caplog.text
    assert _SECRET_VALUE not in caplog.text


def test_a_refused_role_change_is_logged_and_still_answers_on_stderr(capsys, caplog):
    parser = argparse.ArgumentParser(prog="admin-revoke")
    parser.add_argument("username")

    def refuse(db, args):
        raise AdminAccountError("the last admin can't be revoked")

    with caplog.at_level(logging.DEBUG, logger=admin_cli._log.name):
        assert admin_cli._role_change(refuse, parser, ["bob"]) == 1

    assert "admin-revoke: the last admin can't be revoked" in capsys.readouterr().err
    assert "role change refused: the last admin can't be revoked" in caplog.text


def test_a_refusal_prints_one_line_only(capsys):
    """The log record is DEBUG: the command's log shares stderr with its one-line answer."""

    def refuse(db):
        raise ActionRefused(404, "no account is called 'ghost'")

    assert cli_support.run("user-status", refuse) == 1
    assert capsys.readouterr().err.strip().splitlines() == ["user-status: no account is called 'ghost'"]
