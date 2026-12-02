#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 10:24:56.822751
Revised: 2026/12/01 10:28:46.839586

Item 66: the Renar export carries each watch's place and streaming service, and an import
keeps them. The round trip."""

import pytest
from _place_helpers import episode_places, stored_service, user_id
from test_renar_import import _download_export, _register_and_login, _wait_for_ready

pytestmark = pytest.mark.regression

KNOWN = 8801


def test_an_export_round_trips_the_place_and_a_known_service(client, alice):
    alice_user, headers = alice
    stored_service(KNOWN)
    show = client.post(
        "/media", json={"media_type": "tv_show", "title": "Round Trip Place", "total_episodes": 2}, headers=headers
    ).json()
    client.put(f"/media/{show['id']}/episodes/1/1", json={"watched": True}, headers=headers)
    client.put(
        f"/media/{show['id']}/watch-place",
        json={"season": 1, "episode": 1, "place": "streaming", "provider_id": KNOWN},
        headers=headers,
    )
    archive = _download_export(client, headers)
    dana = _register_and_login(client, "dana_place")
    r = client.post(
        "/import", files={"file": ("renar-export.7z", archive, "application/x-7z-compressed")}, headers=dana
    )
    assert r.status_code == 202, r.text
    assert _wait_for_ready(client, dana)["error"] is None
    dana_id = user_id(client, dana)
    assert ("streaming", KNOWN) in episode_places(dana_id)
    assert episode_places(alice_user["id"]) == [("streaming", KNOWN)]
