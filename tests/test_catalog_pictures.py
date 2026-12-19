#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 20:38:09.308729
Revised: 2026/12/20 00:22:55.594633

The ``/images/`` routes for people, alternate artwork, episode stills and
edition covers (item 85). Each is public, fetched once from its catalog, then
served from the image store; a size outside the list is a 404 before any
fetch. The title posters and backdrops are in test_catalog_images.py.
"""

import pytest
from _catalog_helpers import SEASON, seed_title
from _openlibrary_helpers import WORK

from renar_backend.database import SessionLocal
from renar_backend.image_urls import artwork_id_for
from renar_backend.models import Edition, MediaType, Person

pytestmark = pytest.mark.regression

JPEG = b"\xff\xd8\xff\xe0" + b"picture" * 40
COVER_ID = 14348537


def _film(db) -> int:
    return seed_title(
        db, MediaType.film, tmdb_id=603, title="The Matrix", poster_url="https://image.tmdb.org/t/p/w500/matrix.jpg"
    )


def test_an_episode_still_comes_from_the_season_payload(client, fake_tmdb):
    fake_tmdb.json["/tv/1399/season/1"] = SEASON
    fake_tmdb.bytes["/t/p/w300/still1.jpg"] = JPEG
    with SessionLocal() as db:
        title_id = seed_title(db, MediaType.tv_show, tmdb_id=1399, title="Game of Thrones")
    assert client.get(f"/images/titles/{title_id}/seasons/1/episodes/1/still").content == JPEG


def test_an_episode_without_a_still_is_404(client, fake_tmdb):
    fake_tmdb.json["/tv/1399/season/1"] = SEASON
    with SessionLocal() as db:
        title_id = seed_title(db, MediaType.tv_show, tmdb_id=1399, title="Game of Thrones")
    assert client.get(f"/images/titles/{title_id}/seasons/1/episodes/2/still").status_code == 404
    assert client.get(f"/images/titles/{title_id}/seasons/1/episodes/9/still").status_code == 404


def test_a_still_of_a_film_or_an_unknown_episode_number_is_404(client, fake_tmdb):
    with SessionLocal() as db:
        film = _film(db)
    assert client.get(f"/images/titles/{film}/seasons/1/episodes/1/still").status_code == 404


def test_a_person_photo_is_their_tmdb_profile(client, fake_tmdb):
    fake_tmdb.bytes["/t/p/w185/keanu.jpg"] = JPEG
    with SessionLocal() as db:
        person = Person(tmdb_id=101, name="Keanu Reeves", profile_path="/keanu.jpg")
        db.add(person)
        db.commit()
        person_id = person.id
    assert client.get(f"/images/people/{person_id}").content == JPEG
    assert client.get(f"/images/people/{person_id}", params={"size": "w185"}).status_code == 200


def test_a_person_without_a_photo_or_unknown_is_404(client, fake_tmdb):
    with SessionLocal() as db:
        person = Person(tmdb_id=102, name="No Photo", profile_path=None)
        db.add(person)
        db.commit()
        person_id = person.id
    assert client.get(f"/images/people/{person_id}").status_code == 404
    assert client.get("/images/people/999999").status_code == 404


def test_an_artwork_id_serves_its_catalog_picture_at_the_size_asked(client, fake_tmdb):
    artwork = artwork_id_for("/alt1.jpg")
    fake_tmdb.bytes["/t/p/w185/alt1.jpg"] = JPEG
    assert client.get(f"/images/artwork/{artwork}", params={"size": "w185"}).content == JPEG


def test_a_bad_artwork_id_is_404_before_any_request(client, fake_tmdb):
    for bad in ("not!base64", "bm90LWFuLWltYWdl"):
        assert client.get(f"/images/artwork/{bad}").status_code == 404
    assert fake_tmdb.image_calls == []


def test_an_edition_cover_is_the_open_library_cover(client, fake_openlibrary):
    fake_openlibrary.bytes[f"/b/id/{COVER_ID}-L.jpg"] = JPEG
    with SessionLocal() as db:
        title_id = seed_title(db, MediaType.book, openlibrary_work_id=WORK, title="Pride")
        edition = Edition(title_id=title_id, openlibrary_edition_id="OL7353617M", cover_id=COVER_ID)
        db.add(edition)
        db.commit()
        edition_id = edition.id
    assert client.get(f"/images/editions/{edition_id}").content == JPEG


def test_an_edition_without_a_cover_or_unknown_is_404(client, fake_openlibrary):
    with SessionLocal() as db:
        title_id = seed_title(db, MediaType.book, openlibrary_work_id=WORK, title="Pride")
        edition = Edition(title_id=title_id, openlibrary_edition_id="OL7353618M", cover_id=None)
        db.add(edition)
        db.commit()
        edition_id = edition.id
    assert client.get(f"/images/editions/{edition_id}").status_code == 404
    assert client.get("/images/editions/999999").status_code == 404
