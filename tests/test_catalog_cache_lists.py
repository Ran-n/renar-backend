#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 20:38:09.224508
Revised: 2026/12/10 22:01:37.091593

The catalog lists over the TMDB cache (item 85): search, popular and trending
fall back to the titles Renar holds when TMDB is down, and a premium user's
custom poster wins in the lists only for that user.
"""

from datetime import timedelta

import pytest
from _cache_helpers import _png_b64, _set_premium, add_show
from fastapi import HTTPException, status

from renar_backend.database import SessionLocal
from renar_backend.models import User, utcnow
from renar_backend.routers import catalog as catalog_router


@pytest.fixture
def db():
    session = SessionLocal()
    yield session
    session.close()


def test_trending_shows_premium_users_custom_poster(client, alice, monkeypatch):
    """A premium user's custom poster (set on their LibraryEntry) must win
    over the shared TMDB poster in the catalog lists, since the shared Title
    row is never updated."""
    user, headers = alice
    item = add_show(client, headers, monkeypatch, tmdb_id=100)
    _set_premium(user["id"])
    r = client.put(f"/media/{item['id']}/poster", json={"image_b64": _png_b64()}, headers=headers)
    assert r.status_code == 200
    custom_poster_url = r.json()["custom_poster_url"]
    assert custom_poster_url

    monkeypatch.setattr(
        catalog_router,
        "tmdb_get",
        lambda path, params=None: {"results": [{"id": 100, "name": "The Show", "poster_path": "/stale.jpg"}]},
    )
    r = client.get("/catalog/trending", params={"type": "series", "language": "en"}, headers=headers)
    assert r.status_code == 200
    result = next(x for x in r.json() if x["id"] == item["title_id"])
    assert result["poster_url"] == custom_poster_url


def test_search_falls_back_to_local_catalog_when_tmdb_down(client, alice, monkeypatch):
    _, headers = alice
    item = add_show(client, headers, monkeypatch, tmdb_id=100)

    def _search_down(path, params=None):
        raise HTTPException(status_code=status.HTTP_502_BAD_GATEWAY, detail="Could not reach TMDB")

    monkeypatch.setattr(catalog_router, "tmdb_get", _search_down)
    r = client.get("/catalog/search", params={"type": "series", "q": "show"}, headers=headers)
    assert r.status_code == 200
    result = next(x for x in r.json() if x["id"] == item["title_id"])
    assert result["title"] == "The Show"


def test_search_404_does_not_fall_back(client, alice, monkeypatch):
    """A genuine "nothing found" from TMDB is not TMDB being down: it must
    surface as an error, not silently swap in local titles."""
    _, headers = alice

    def _search_404(path, params=None):
        raise HTTPException(status_code=status.HTTP_404_NOT_FOUND, detail="Not found")

    monkeypatch.setattr(catalog_router, "tmdb_get", _search_404)
    r = client.get("/catalog/search", params={"type": "series", "q": "show"}, headers=headers)
    assert r.status_code == 404


def test_popular_falls_back_to_local_catalog_ranked_by_library_adds(client, alice, bob, make_user, monkeypatch):
    _, alice_headers = alice
    _, bob_headers = bob
    _, carol_headers = make_user("carol")
    add_show(client, alice_headers, monkeypatch, tmdb_id=100)  # 1 add
    second = add_show(client, bob_headers, monkeypatch, tmdb_id=200)  # 2 adds
    add_show(client, carol_headers, monkeypatch, tmdb_id=200)

    def _popular_down(path, params=None):
        raise HTTPException(status_code=status.HTTP_502_BAD_GATEWAY, detail="Could not reach TMDB")

    monkeypatch.setattr(catalog_router, "tmdb_get", _popular_down)
    r = client.get("/catalog/popular", params={"type": "series"}, headers=alice_headers)
    assert r.status_code == 200
    ids = [x["id"] for x in r.json()]
    assert ids[0] == second["title_id"]  # more library adds ranks first


def test_trending_ignores_custom_poster_without_premium(client, alice, monkeypatch, db):
    """A lapsed/non-premium user must see the shared TMDB poster, matching
    the premium gate on the library entry's own poster."""
    user, headers = alice
    item = add_show(client, headers, monkeypatch, tmdb_id=101)
    _set_premium(user["id"])
    client.put(f"/media/{item['id']}/poster", json={"image_b64": _png_b64()}, headers=headers)
    db.get(User, user["id"]).premium_until = utcnow() - timedelta(days=1)
    db.commit()

    monkeypatch.setattr(
        catalog_router,
        "tmdb_get",
        lambda path, params=None: {"results": [{"id": 101, "name": "The Show", "poster_path": "/fresh.jpg"}]},
    )
    r = client.get("/catalog/trending", params={"type": "series", "language": "en"}, headers=headers)
    assert r.status_code == 200
    result = next(x for x in r.json() if x["id"] == item["title_id"])
    assert result["poster_url"] == f"/images/titles/{item['title_id']}/poster?size=w342"
