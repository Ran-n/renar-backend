#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/13 21:53:28.475503
Revised: 2026/12/13 21:53:28.475503

A Renar export's premium profile settings (users/renar_import.py): an account
whose subscription has lapsed gets only the free ones, as PATCH /auth/profile
and PATCH /premium/style would refuse the others; a subscribed one gets them all.
"""

from test_export import _set_premium
from test_import_limits import _import

_PREMIUM_PROFILE = {"theme": "nord", "home_progress_style": "capsule", "ring_color": "#ff0000", "language": "es"}


def test_a_lapsed_account_gets_only_the_free_settings(client, alice):
    user, headers = alice
    assert _import(user["id"], profile=_PREMIUM_PROFILE)["error"] is None
    me = client.get("/auth/me", headers=headers).json()
    assert (me["language"], me["theme"], me["home_progress_style"], me["ring_color"]) == (
        "es",
        "gruvbox",
        "rings",
        None,
    )


def test_a_subscribed_account_gets_every_setting(client, alice):
    user, headers = alice
    _set_premium(user["id"])
    assert _import(user["id"], profile=_PREMIUM_PROFILE)["error"] is None
    me = client.get("/auth/me", headers=headers).json()
    assert (me["theme"], me["home_progress_style"], me["ring_color"]) == ("nord", "capsule", "#ff0000")
