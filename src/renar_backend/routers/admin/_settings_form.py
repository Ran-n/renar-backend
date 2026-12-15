#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/25 09:29:06.993381
Revised: 2026/12/10 02:51:24.433982

The Site Settings form's side of a save: its bounds and checks live in
site_settings_edit.py (shared with the ``site-setting`` command), and this
module writes the save's audit lines, one per change, naming the admin.
"""

import logging

from ...site_settings_edit import BOUNDS, SENDER_ADDRESS_MAX, SENDER_NAME_MAX, Saved, SiteSettingsForm

__all__ = ["BOUNDS", "SENDER_ADDRESS_MAX", "SENDER_NAME_MAX", "SiteSettingsForm", "log_changes"]

_log = logging.getLogger(__name__)


def log_changes(saved: Saved, admin_user: str) -> None:
    """One audit line per changed setting."""
    for name, old, new in saved.changes:
        _log.info("admin=%s changed site setting %s: %r -> %r", admin_user, name, old, new)
