#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 03:01:03.175434
Revised: 2026/12/26 01:09:51.420644

Saving the site settings holds the settings row's lock for the whole save, so
two admins saving at once take turns (src/renar_backend/site_settings_edit.py)."""

import threading

import pytest
from _waits import PATIENCE_S

from renar_backend import site_settings, site_settings_edit
from renar_backend.database import SessionLocal
from renar_backend.models import SiteSettings

pytestmark = pytest.mark.regression


def test_a_second_save_waits_while_another_holds_the_settings_row():
    with SessionLocal() as db:
        form = site_settings_edit.SiteSettingsForm(
            **site_settings_edit.stored_form(site_settings.get_site_settings(db))
        )
        loaded = site_settings_edit.fingerprint(site_settings.get_site_settings(db))
        db.commit()
    holder = SessionLocal()
    holder.get(SiteSettings, 1, with_for_update=True)  # the first admin's save, still running
    finished = threading.Event()

    def second_save():
        with SessionLocal() as db:
            site_settings_edit.save(db, form, loaded)
        finished.set()

    worker = threading.Thread(target=second_save, daemon=True)
    worker.start()
    try:
        assert not finished.wait(0.5), "the second save ran past the first one's row lock"
    finally:
        holder.rollback()
        holder.close()
    assert finished.wait(PATIENCE_S)
    worker.join(PATIENCE_S)
