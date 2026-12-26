#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 02:48:56.598499
Revised: 2026/12/26 01:09:51.191135

The server's site-wide commands (site_cli.py) on the real Postgres test
schema: each changes what the admin panel's page changes, with the page's
bounds and checks, and each refusal is one stderr line and exit 1.
"""

from datetime import UTC, datetime

import pytest
from _cli_helpers import refusal
from conftest import register

from renar_backend import legal_notices, site_cli, task_runs
from renar_backend.database import SessionLocal
from renar_backend.models import LegalNotice, MailStatus, SiteSettings, User

TASK = task_runs.TASKS[0].key


def _stored() -> SiteSettings:
    with SessionLocal() as db:
        return db.get(SiteSettings, 1)


def _out(capsys) -> str:
    return capsys.readouterr().out


# ---------- site-setting ----------


def test_setting_lists_shows_and_changes(capsys, caplog):
    assert site_cli.setting_main([]) == 0
    assert "rate_limit_per_minute = " in _out(capsys)
    with caplog.at_level("INFO"):
        assert site_cli.setting_main(["ban_minutes", "37"]) == 0
    assert _out(capsys) == "ban_minutes = 37\nThe running server uses it within 5 seconds.\n"
    assert _stored().ban_minutes == 37
    assert "admin=shell changed site setting ban_minutes" in caplog.text
    assert site_cli.setting_main(["ban_minutes"]) == 0
    assert _out(capsys) == "ban_minutes = 37\n"
    assert site_cli.setting_main(["ban_minutes", "37"]) == 0
    assert "(unchanged)" in _out(capsys)


def test_setting_a_limit_has_the_pages_minimum_but_an_old_low_one_stays(capsys):
    assert site_cli.setting_main([]) == 0
    with SessionLocal() as db:
        db.get(SiteSettings, 1).probe_ban_threshold = 1
        db.commit()
    assert site_cli.setting_main(["ban_minutes", "37"]) == 0
    assert site_cli.setting_main(["probe_ban_threshold", "4"]) == 1
    assert refusal(capsys, "site-setting") == "probe_ban_threshold: the lowest value is 5"
    assert (_stored().ban_minutes, _stored().probe_ban_threshold) == (37, 1)


def test_setting_lists_are_comma_separated_and_ips_canonical(capsys):
    assert site_cli.setting_main(["exempt_ips", "10.0.0.1, 0:0::1"]) == 0
    assert _stored().exempt_ips == ["10.0.0.1", "::1"]
    assert "exempt_ips = 10.0.0.1, ::1" in _out(capsys)


def test_turning_confirmation_off_confirms_every_account(client, capsys, caplog):
    user_id = register(client, "nora")["id"]
    with SessionLocal() as db:
        db.get(User, user_id).email_confirmed = False
        db.get(SiteSettings, 1).email_confirmation_enabled = True
        db.commit()
    with caplog.at_level("INFO"):
        assert site_cli.setting_main(["email_confirmation_enabled", "off"]) == 0
    with SessionLocal() as db:
        assert (db.get(User, user_id).email_confirmed, db.get(User, user_id).email_confirmation_bypassed) == (
            True,
            True,
        )
    assert "admin=shell disabled email confirmation: bulk-confirmed 1 accounts" in caplog.text


@pytest.mark.parametrize(
    ("argv", "reason"),
    [
        (["nope", "1"], "no site setting is called 'nope'"),
        (["ban_minutes", "0"], "ban_minutes: Input should be greater than or equal to 1"),
        (["exempt_ips", "not-an-ip"], "Exempt IPs: 'not-an-ip' isn't an IP address"),
    ],
    ids=["unknown", "out-of-bounds", "bad-ip"],
)
def test_setting_refusals_change_nothing(capsys, argv, reason):
    assert site_cli.setting_main([]) == 0
    before = _out(capsys)
    assert site_cli.setting_main(argv) == 1
    assert refusal(capsys, "site-setting") == reason
    assert site_cli.setting_main([]) == 0
    assert _out(capsys) == before


# ---------- site-task, site-task-interval ----------


def test_task_lists_shows_and_switches(capsys):
    assert site_cli.task_main([]) == 0
    assert len(_out(capsys).splitlines()) == len(task_runs.TASKS)
    assert site_cli.task_main([TASK, "off"]) == 0
    assert task_runs.is_enabled(TASK) is False
    assert "within 5 seconds" in _out(capsys)
    assert site_cli.task_main([TASK]) == 0
    assert _out(capsys) == f"{TASK} = off, every {task_runs.get_interval_minutes(TASK)} min\n"
    assert site_cli.task_main([TASK, "on"]) == 0
    assert task_runs.is_enabled(TASK) is True


def test_task_interval_is_set_within_the_bounds(capsys):
    assert site_cli.task_interval_main([TASK, "42"]) == 0
    assert task_runs.get_interval_minutes(TASK) == 42
    assert site_cli.task_interval_main([TASK, "0"]) == 1
    assert refusal(capsys, "site-task-interval") == "The interval must be 1-10080 minutes"
    assert task_runs.get_interval_minutes(TASK) == 42


@pytest.mark.parametrize(
    ("main", "prog", "argv"),
    [
        (site_cli.task_main, "site-task", ["nope"]),
        (site_cli.task_main, "site-task", ["nope", "on"]),
        (site_cli.task_interval_main, "site-task-interval", ["nope", "5"]),
    ],
)
def test_an_unknown_task_is_refused(capsys, main, prog, argv):
    assert main(argv) == 1
    assert refusal(capsys, prog) == "Unknown periodic task"


# ---------- site-premium ----------


def test_premium_lists_shows_and_switches(capsys):
    assert site_cli.premium_main([]) == 0
    assert "ranking = " in _out(capsys)
    assert site_cli.premium_main(["ranking", "off"]) == 0
    assert _stored().premium_ranking_enabled is False
    assert site_cli.premium_main(["ranking"]) == 0
    assert _out(capsys).endswith("ranking = off\n")
    assert site_cli.premium_main(["ranking", "on"]) == 0
    assert _stored().premium_ranking_enabled is True


@pytest.mark.parametrize("argv", [["nope"], ["nope", "off"]])
def test_an_unknown_perk_is_refused(capsys, argv):
    assert site_cli.premium_main(argv) == 1
    assert refusal(capsys, "site-premium") == "Unknown premium feature"


# ---------- legal-notices-send ----------


@pytest.fixture
def old_account(client, monkeypatch):
    monkeypatch.setattr(legal_notices.mailer, "deliver", lambda *a, **k: MailStatus.sent)
    monkeypatch.setattr(legal_notices, "last_outcome", None)
    user_id = register(client, "oldie")["id"]
    with SessionLocal() as db:
        db.get(User, user_id).created_at = datetime(2026, 10, 1, tzinfo=UTC)
        db.commit()


def test_legal_notices_need_the_owners_approval(old_account, capsys):
    assert site_cli.legal_notices_main([]) == 1
    assert refusal(capsys, "legal-notices-send") == "confirm the owner approved the text with --owner-approved"
    with SessionLocal() as db:
        assert db.query(LegalNotice).count() == 0


def test_legal_notices_tell_the_accounts(old_account, capsys):
    assert site_cli.legal_notices_main(["--owner-approved"]) == 0
    assert _out(capsys) == "1 accounts told (1 in the app), 1 e-mails sent, 0 failed.\n"


def test_legal_notices_say_when_a_send_is_already_running(old_account, capsys):
    with legal_notices._running:
        assert site_cli.legal_notices_main(["--owner-approved"]) == 0
    assert "a send is already running." in _out(capsys)
