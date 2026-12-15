#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 04:45:28.551382
Revised: 2026/12/14 04:45:28.551382

A TMDB answer whose shape the catalog can't read (routers/_catalog_map.py
malformed_is_unavailable) is the catalog's Unavailable answer: a logged 502
with the film catalog's message, never a 500.
"""

import pytest
from _catalog_helpers import seed_title

from renar_backend.database import SessionLocal
from renar_backend.models import MediaType

pytestmark = pytest.mark.regression

UNAVAILABLE = "The film catalog is unavailable"


def test_a_search_result_that_is_not_an_object_is_a_502(client, alice, fake_tmdb):
    fake_tmdb.json["/search/movie"] = {"results": ["not a film"]}
    r = client.get("/catalog/search", params={"q": "matrix", "type": "film"}, headers=alice[1])
    assert r.status_code == 502, r.text
    assert r.json()["detail"] == UNAVAILABLE


def test_artwork_listed_as_an_object_instead_of_a_list_is_a_502(client, alice, fake_tmdb):
    fake_tmdb.json["/movie/603/images"] = {"posters": {"file_path": "/a.jpg"}}
    with SessionLocal() as db:
        film = seed_title(db, MediaType.film, tmdb_id=603, title="The Matrix")
    r = client.get(f"/catalog/{film}/artwork", params={"kind": "poster"}, headers=alice[1])
    assert r.status_code == 502, r.text
    assert r.json()["detail"] == UNAVAILABLE


def test_a_season_whose_episodes_are_not_a_list_is_a_502(client, alice, fake_tmdb):
    fake_tmdb.json["/tv/1399/season/1"] = {"episodes": "not a list"}
    with SessionLocal() as db:
        series = seed_title(db, MediaType.tv_show, tmdb_id=1399, title="Game of Thrones")
    r = client.get(f"/catalog/{series}/seasons/1", headers=alice[1])
    assert r.status_code == 502, r.text
    assert r.json()["detail"] == UNAVAILABLE
