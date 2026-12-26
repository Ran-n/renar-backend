#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/25 09:29:06.993381
Revised: 2026/12/26 01:09:50.652138

The Site Settings form's side of a save: its bounds and checks live in
site_settings_edit.py (shared with the ``site-setting`` command), and this
module writes the save's audit lines, one per change, naming the admin.
"""

import logging

from ...site_settings_edit import BOUNDS, SENDER_ADDRESS_MAX, SENDER_NAME_MAX, Saved, SiteSettingsForm

__all__ = ["BOUNDS", "SENDER_ADDRESS_MAX", "SENDER_NAME_MAX", "SettingsPageForm", "log_changes"]

_log = logging.getLogger(__name__)


class SettingsPageForm(SiteSettingsForm):
    """The page's form: the settings and the fingerprint of the ones it was loaded with. Without
    one (a page from before it existed) the save counts as out of date."""

    loaded: str = ""


def log_changes(saved: Saved, admin_user: str) -> None:
    """One audit line per changed setting."""
    for name, old, new in saved.changes:
        _log.info("admin=%s changed site setting %s: %r -> %r", admin_user, name, old, new)
