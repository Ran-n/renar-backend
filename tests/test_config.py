#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/09 23:21:24.134855
Revised: 2026/12/29 18:55:51.347548

Settings validation that must fail at boot rather than at first use.

The retired shared admin login (``ADMIN_USERNAME``, ``ADMIN_PASSWORD_HASH``,
``ADMIN_PASSWORD``, ``ADMIN_TOTP_SECRET``) still loads, so the commands run
and the owner can grant an account first, but the server refuses to start
while any of it is in ``.env``, saying what to do, never the value.
"""

import re
from pathlib import Path

import pytest
from pydantic import ValidationError

from renar_backend.config import _RUST_ONLY, Settings, settings
from renar_backend.database import SessionLocal
from renar_backend.main import refuse_a_leftover_admin_login
from renar_backend.models import AdminRole
from renar_backend.users import admin_accounts
from renar_backend.users.admin_accounts import LEFTOVER_LOGIN_KEYS


@pytest.mark.parametrize("key", LEFTOVER_LOGIN_KEYS)
def test_a_leftover_login_line_still_loads_so_the_commands_run(key):
    assert getattr(Settings(**{key.lower(): "SENTINEL-value"}), key.lower()) == "SENTINEL-value"


def test_no_leftover_login_lets_the_server_start(client):
    refuse_a_leftover_admin_login()


@pytest.mark.parametrize("key", LEFTOVER_LOGIN_KEYS)
def test_a_leftover_without_an_admin_says_to_grant_one_first(client, monkeypatch, caplog, key):
    monkeypatch.setattr(settings, key.lower(), "SENTINEL-value")

    with pytest.raises(RuntimeError) as exc:
        refuse_a_leftover_admin_login()

    assert key in str(exc.value) and "uv run admin-grant <username> admin" in str(exc.value)
    assert "SENTINEL" not in str(exc.value) and "SENTINEL" not in caplog.text


def test_a_leftover_with_an_admin_says_to_delete_it(client, admin_enabled, monkeypatch):
    monkeypatch.setattr(settings, "admin_username", "root")
    monkeypatch.setattr(settings, "admin_totp_secret", "JBSWY3DPEHPK3PXP")

    with pytest.raises(RuntimeError) as exc:
        refuse_a_leftover_admin_login()

    message = str(exc.value)
    assert message.startswith("ADMIN_USERNAME, ADMIN_TOTP_SECRET in .env")
    assert "delete these lines" in message and "admin-grant" not in message


def test_a_moderator_alone_is_not_enough_to_drop_the_shared_login(client, make_user, monkeypatch):
    make_user("mia")
    with SessionLocal() as db:
        admin_accounts.grant(db, "mia", AdminRole.moderator)
    monkeypatch.setattr(settings, "admin_username", "root")

    with pytest.raises(RuntimeError, match="First give your own account the admin role"):
        refuse_a_leftover_admin_login()


def test_log_level_accepts_any_case_and_rejects_an_unknown_one():
    assert Settings().log_level == "INFO"
    assert Settings(log_level=" debug ").log_level == "DEBUG"
    for bad in ("loud", 10):
        with pytest.raises(ValidationError, match="log_level"):
            Settings(log_level=bad)


def test_the_rust_servers_own_settings_in_a_shared_env_file_are_passed_over(tmp_path):
    docs = Path(__file__).parents[1] / "docs" / "environment-variables.md"
    documented = re.findall(r"^\| `(\w+)` \|[^|]*\| \*\*Rust server only", docs.read_text(encoding="utf-8"), re.M)
    assert sorted(name.lower() for name in documented) == sorted(_RUST_ONLY)
    env_file = tmp_path / ".env"
    env_file.write_text("".join(f"{name}=x\n" for name in documented), encoding="utf-8")
    Settings(_env_file=env_file)
    env_file.write_text("NOBODY_KNOWS_THIS=x\n", encoding="utf-8")
    with pytest.raises(ValidationError, match="nobody_knows_this"):
        Settings(_env_file=env_file)


def test_settings_repr_prints_no_secret():
    """A failing assertion once printed the whole Settings object, keys included."""
    secrets = {
        name: f"SENTINEL-{name}"
        for name in Settings.model_fields
        if name.endswith(("_key", "_token", "_secret", "_password")) and not name.endswith("site_key")
    } | {
        "database_url": "postgresql+psycopg://u:{}@h/d".format("SENTINEL-db"),
        "admin_username": "SENTINEL-user",
        "admin_password_hash": "SENTINEL-hash",
    }
    settings = Settings.model_construct(**secrets)
    assert len(secrets) >= 10
    assert "SENTINEL" not in repr(settings)
    assert "SENTINEL" not in str(settings)
