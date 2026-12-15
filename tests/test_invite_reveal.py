#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 03:01:03.756367
Revised: 2026/12/14 03:43:42.881178

A new invite code reaches the operator's screen once, without being in the
redirect's URL (routers/admin/invites.py, users/shown_once.py)."""

import logging

import pytest

from renar_backend.database import SessionLocal
from renar_backend.models import InviteCode
from renar_backend.users import shown_once
from renar_backend.users.shown_once import ShownOnce

pytestmark = pytest.mark.regression


def test_the_new_code_is_shown_once_and_never_in_the_redirect(client, admin_enabled):
    """Regression: the code rode in ?generated=, into access logs, history and Referer."""
    r = client.post("/admin/invites/create", headers=admin_enabled, follow_redirects=False)
    assert r.status_code == 303
    with SessionLocal() as db:
        code = db.query(InviteCode).one().code
    location = r.headers["location"]
    assert code not in location and "generated" not in location

    first = client.get(location, headers=admin_enabled).text
    assert f'class="just-generated-code">{code}<' in first
    second = client.get(location, headers=admin_enabled).text
    assert 'class="just-generated-code"' not in second  # the code is in the list below, not the banner


def test_a_made_up_or_missing_token_shows_nothing(client, admin_enabled):
    for query in ("", "?shown=", "?shown=not-a-real-token"):
        assert 'class="just-generated"' not in client.get(f"/admin/invites{query}", headers=admin_enabled).text


def test_a_held_value_is_taken_once():
    store = ShownOnce(lifetime_seconds=60, max_items=10)
    token = store.put("CODE-1")
    assert store.take(token) == "CODE-1"
    assert store.take(token) is None


def test_an_unspent_value_expires(monkeypatch):
    store = ShownOnce(lifetime_seconds=60, max_items=10)
    now = [1000.0]
    monkeypatch.setattr(shown_once.time, "monotonic", lambda: now[0])
    token = store.put("CODE-1")
    now[0] += 61
    assert store.take(token) is None


def test_the_store_is_bounded_and_drops_the_oldest(caplog):
    caplog.set_level(logging.WARNING, logger="renar_backend")
    store = ShownOnce(lifetime_seconds=60, max_items=2)
    first = store.put("one")
    second = store.put("two")
    third = store.put("three")
    assert store.take(first) is None
    assert (store.take(second), store.take(third)) == ("two", "three")
    assert "dropped unseen" in caplog.text
