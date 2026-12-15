#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 18:51:07.997329
Revised: 2026/12/14 18:51:07.997329

A premium user's custom poster in a title's detail page, as in the search and
local answers (catalog answers, item 2): it shows for that user only, and a
user without one sees the shared catalog poster.
"""

import pytest
from _cache_helpers import _png_b64, _set_premium, add_show

from renar_backend.image_urls import title_image_url

pytestmark = pytest.mark.regression


def test_details_show_the_premium_users_custom_poster(client, alice, monkeypatch):
    user, headers = alice
    item = add_show(client, headers, monkeypatch, tmdb_id=100)
    _set_premium(user["id"])
    r = client.put(f"/media/{item['id']}/poster", json={"image_b64": _png_b64()}, headers=headers)
    assert r.status_code == 200, r.text
    custom_poster_url = r.json()["custom_poster_url"]
    assert custom_poster_url

    r = client.get(f"/catalog/{item['title_id']}", headers=headers)
    assert r.status_code == 200, r.text
    assert r.json()["poster_url"] == custom_poster_url


def test_details_show_the_shared_poster_to_a_user_without_a_custom_one(client, alice, bob, monkeypatch):
    _, alice_headers = alice
    _, bob_headers = bob
    item = add_show(client, alice_headers, monkeypatch, tmdb_id=101)
    r = client.get(f"/catalog/{item['title_id']}", headers=bob_headers)
    assert r.status_code == 200, r.text
    assert r.json()["poster_url"] == title_image_url(item["title_id"])
