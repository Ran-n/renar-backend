#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 13:01:13.954898
Revised: 2026/12/14 03:43:41.598477

Branches the clean-code split of the admin, media and update modules left without a test.

Each test names the branch it exists for; they are kept apart from the behaviour files so the
gaps stay visible in one place until those files are split (BACKLOG B39).
"""

from datetime import timedelta
from types import SimpleNamespace

from renar_backend import site_settings, task_runs, update_check
from renar_backend.config import settings
from renar_backend.database import SessionLocal
from renar_backend.media.image_service import image_row_for
from renar_backend.models import EpisodeCustomStill, LibraryEntry, User, utcnow
from renar_backend.routers import media
from renar_backend.routers.admin import settings as admin_settings


def test_revoking_an_unknown_invite_is_a_404(client, admin_enabled):
    r = client.post("/admin/invites/999999/revoke", headers=admin_enabled)
    assert r.status_code == 404


def test_enabling_a_periodic_task_turns_it_on(client, admin_enabled, monkeypatch):
    enabled = []
    monkeypatch.setattr(task_runs, "enable_task", lambda key: enabled.append(key))
    key = task_runs.TASKS[0].key
    client.post(
        "/admin/periodic-tasks/toggle",
        data={"task_key": key, "value": "1"},
        headers=admin_enabled,
        follow_redirects=False,
    )
    assert enabled == [key]


def test_turnstile_warning_is_empty_once_both_keys_are_set(monkeypatch):
    monkeypatch.setattr(settings, "prod_turnstile_site_key", "site")
    monkeypatch.setattr(settings, "prod_turnstile_secret_key", "secret")
    assert admin_settings._turnstile_warning() == ""


def test_brevo_warning_is_empty_once_the_key_is_set(monkeypatch):
    monkeypatch.setattr(settings, "brevo_api_key", "key")
    assert admin_settings._brevo_key_warning() == ""


def test_brevo_warning_shows_in_both_e_mail_sections_while_the_key_is_unset(monkeypatch):
    monkeypatch.setattr(settings, "brevo_api_key", "")
    ss = site_settings.current()
    for section in (admin_settings._registration_section(ss), admin_settings._email_section(ss)):
        assert section.count("BREVO_API_KEY is not set") == 1


def test_custom_stills_are_withheld_once_the_owner_is_not_premium():
    item = SimpleNamespace(owner=SimpleNamespace(is_premium=False))
    assert media._custom_stills_out(None, item) == []


def test_git_update_sources_pass_the_commit_shas_to_the_helper():
    status = SimpleNamespace(mode=update_check.MODE_GIT, head_sha="aaaa1111", remote_sha="bbbb2222")
    args = update_check._source_args(status, None)
    assert args[:1] == ["--git"]
    assert args[-4:] == ["--from-sha", "aaaa1111", "--to-sha", "bbbb2222"]


def test_custom_stills_are_listed_for_a_premium_owner(client, alice):
    user, headers = alice
    entry = client.post("/media", json={"media_type": "film", "title": "Heat"}, headers=headers).json()
    db = SessionLocal()
    try:
        still = image_row_for(b"custom still bytes", db)
        db.get(User, user["id"]).premium_until = utcnow() + timedelta(days=30)
        db.add(EpisodeCustomStill(media_item_id=entry["id"], season=1, episode=2, still_image_id=still.id))
        db.commit()
        stills = media._custom_stills_out(db, db.get(LibraryEntry, entry["id"]))
    finally:
        db.close()
    assert [(s["season"], s["episode"]) for s in stills] == [(1, 2)]
    assert stills[0]["still_url"].startswith("/images/")
