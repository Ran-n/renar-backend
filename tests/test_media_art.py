#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 19:46:47.002416
Revised: 2026/12/10 19:55:07.106334

Media library pictures and episode details: custom posters, backdrops and stills, and poster URLs.
"""

import pytest
from _catalog_helpers import catalog_title_id
from _media_helpers import _create, _png_b64, _set_premium

pytestmark = pytest.mark.regression


# ---------- _derive_season_episode early returns (lines 462, 471-472) ----------


def test_patch_episodes_watched_zero_skips_derive_season(client, alice):
    """PATCH with episodes_watched=0 (no explicit season/ep) triggers
    _derive_season_episode but returns early on line 462 (not item.episodes_watched)."""
    _, headers = alice
    show = _create(client, headers, media_type="tv_show", title="Dark")
    r = client.patch(f"/media/{show['id']}", json={"episodes_watched": 0}, headers=headers)
    assert r.status_code == 200
    # episodes_watched stays 0, no season/episode derived
    assert r.json()["episodes_watched"] == 0


def test_patch_episodes_watched_without_catalog_rows(client, alice):
    """PATCH with episodes_watched=5 triggers _derive_season_episode; when there
    are no Episode rows for the title the function returns early (lines 471-472)."""
    _, headers = alice
    show = _create(client, headers, media_type="tv_show", title="Dark")
    r = client.patch(f"/media/{show['id']}", json={"episodes_watched": 5}, headers=headers)
    assert r.status_code == 200
    # episodes_watched updated; current_season/current_episode stay None (no catalog)
    assert r.json()["episodes_watched"] == 5


# ---------- custom posters / backdrops (728->731, 746-752, 763-771) ----------


def test_clear_custom_poster_no_existing_poster_is_noop(client, alice):
    """Clearing a custom poster when none is set (old_image_id is None) takes
    the False branch at line 728 and still commits cleanly."""
    user, headers = alice
    _set_premium(user["id"])
    item = _create(client, headers, title="Dark", media_type="tv_show")
    # No poster was ever set; clear should succeed without GC-ing anything.
    r = client.delete(f"/media/{item['id']}/poster", headers=headers)
    assert r.status_code == 200
    assert r.json()["custom_poster_url"] is None


def test_clear_custom_poster_removes_existing_poster(client, alice):
    """Clearing when a custom poster exists (old_image_id is not None) flushes
    and GC-s the old image (True branch at 728->731)."""
    user, headers = alice
    _set_premium(user["id"])
    item = _create(client, headers, title="Dark", media_type="tv_show")
    # Set a custom poster first.
    client.put(f"/media/{item['id']}/poster", json={"image_b64": _png_b64()}, headers=headers)
    # Now clear it.
    r = client.delete(f"/media/{item['id']}/poster", headers=headers)
    assert r.status_code == 200
    assert r.json()["custom_poster_url"] is None


def test_set_custom_backdrop_requires_premium(client, alice):
    """set_custom_backdrop is premium-gated — non-premium user gets 403."""
    _, headers = alice
    item = _create(client, headers, title="Dark", media_type="tv_show")
    r = client.put(f"/media/{item['id']}/backdrop", json={"image_b64": _png_b64()}, headers=headers)
    assert r.status_code == 403


def test_set_custom_backdrop_with_premium(client, alice):
    """Premium user can set a custom backdrop (covers lines 746-752)."""
    user, headers = alice
    _set_premium(user["id"])
    item = _create(client, headers, title="Dark", media_type="tv_show")
    r = client.put(f"/media/{item['id']}/backdrop", json={"image_b64": _png_b64()}, headers=headers)
    assert r.status_code == 200
    assert r.json()["custom_backdrop_url"] is not None


def test_clear_custom_backdrop(client, alice):
    """Clear a custom backdrop — covers lines 763-771 (the False branch when
    no backdrop was set, and the True branch after setting one)."""
    user, headers = alice
    _set_premium(user["id"])
    item = _create(client, headers, title="Dark", media_type="tv_show")
    # Clear when none set (old_image_id is None).
    r = client.delete(f"/media/{item['id']}/backdrop", headers=headers)
    assert r.status_code == 200
    assert r.json()["custom_backdrop_url"] is None
    # Set then clear (old_image_id is not None).
    client.put(f"/media/{item['id']}/backdrop", json={"image_b64": _png_b64()}, headers=headers)
    r = client.delete(f"/media/{item['id']}/backdrop", headers=headers)
    assert r.status_code == 200
    assert r.json()["custom_backdrop_url"] is None


# ---------- custom episode stills (lines 778, 803-817, 830-838) ----------


def test_set_custom_episode_still_requires_premium(client, alice):
    """set_custom_episode_still is premium-gated."""
    _, headers = alice
    show = _create(client, headers, media_type="tv_show", title="Dark")
    r = client.put(f"/media/{show['id']}/episodes/1/1/still", json={"image_b64": _png_b64()}, headers=headers)
    assert r.status_code == 403


def test_set_and_clear_custom_episode_still(client, alice):
    """Premium user: set a still then clear it (covers 803-817 and 830-838)."""
    user, headers = alice
    _set_premium(user["id"])
    show = _create(client, headers, media_type="tv_show", title="Dark")
    # Set the still (covers 803-817, including existing=None branch and existing branch).
    r = client.put(f"/media/{show['id']}/episodes/1/1/still", json={"image_b64": _png_b64()}, headers=headers)
    assert r.status_code == 200
    assert r.json()["still_url"] is not None
    # Update it (still already exists → updates still_image_id).
    r2 = client.put(
        f"/media/{show['id']}/episodes/1/1/still", json={"image_b64": _png_b64((30, 200, 30))}, headers=headers
    )
    assert r2.status_code == 200
    # Clear the still (covers 830-838, still is not None).
    r3 = client.delete(f"/media/{show['id']}/episodes/1/1/still", headers=headers)
    assert r3.status_code == 200
    assert r3.json()["still_url"] is None


def test_clear_episode_still_when_none_exists(client, alice):
    """Clearing a still that was never set — still is None, so no GC happens."""
    _, headers = alice
    show = _create(client, headers, media_type="tv_show", title="Dark")
    r = client.delete(f"/media/{show['id']}/episodes/1/1/still", headers=headers)
    assert r.status_code == 200
    assert r.json()["still_url"] is None


# ---------- poster_url ----------


@pytest.mark.parametrize(
    "url",
    [
        "https://tracker.test/p.jpg",
        "http://image.tmdb.org/t/p/w500/a.jpg",
        "https://image.tmdb.org.evil.test/t/p/a.jpg",
        "https://image.tmdb.org@evil.test/t/p/a.jpg",
        "javascript:alert(1)",
    ],
)
def test_a_poster_from_elsewhere_is_not_stored(client, alice, bob, url):
    """The poster lands on the shared Title: every other user's app loads it."""
    _, headers = alice
    body = {"media_type": "film", "title": "Heat", "title_id": catalog_title_id("film", 949, "Heat")}
    r = client.post("/media", json=body | {"poster_url": url}, headers=headers)
    assert r.status_code == 201
    assert r.json()["poster_url"] is None
    _, bob_headers = bob
    assert client.post("/media", json=body, headers=bob_headers).json()["poster_url"] is None


@pytest.mark.parametrize(
    "url", ["https://image.tmdb.org/t/p/w500/a.jpg", "https://artworks.thetvdb.com/banners/a.jpg", None]
)
def test_a_catalog_poster_is_stored(client, alice, url):
    _, headers = alice
    r = client.post("/media", json={"media_type": "film", "title": "Heat", "poster_url": url}, headers=headers)
    body = r.json()
    expected = None if url is None else f"/images/titles/{body['title_id']}/poster?size=w342"
    assert body["poster_url"] == expected
