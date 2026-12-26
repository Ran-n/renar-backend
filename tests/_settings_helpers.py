#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/26 00:51:11.970226
Revised: 2026/12/26 01:09:51.570582

The Site Settings form as the tests send it: what every save carries besides the settings.
"""

from renar_backend import site_settings, site_settings_edit
from renar_backend.database import SessionLocal


def loaded_now() -> dict[str, str]:
    """The hidden field of a page loaded now: the fingerprint of the stored settings."""
    with SessionLocal() as db:
        return {"loaded": site_settings_edit.fingerprint(site_settings.get_site_settings(db))}
