#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 03:19:03.674267
Revised: 2026/12/25 19:50:20.991837

The catalog picture routes (catalog slice): an id-keyed picture is cached for
an hour, not forever, while a content-addressed one stays immutable; an episode
still's season payload is charged to the IP budget before TMDB is asked, and a
film's still costs nothing; a body past the ceiling is refused while it is
read; and /images/{hash} sends the type of the bytes it holds.
"""

import logging

import httpx
import pytest
from _catalog_helpers import SEASON, seed_title
from fastapi import HTTPException

from renar_backend.database import SessionLocal
from renar_backend.http_body import IMAGE_MAX_BYTES, BodyTooLarge
from renar_backend.image_urls import artwork_id_for
from renar_backend.media.fetch_budget import FetchBudget
from renar_backend.media.storage import image_path
from renar_backend.models import MediaType
from renar_backend.openlibrary import openlibrary_http
from renar_backend.routers import _picture_sources, catalog_images
from renar_backend.routers._picture_sources import PictureMissing

pytestmark = pytest.mark.regression

JPEG = b"\xff\xd8\xff\xe0" + b"picture" * 40
PNG = b"\x89PNG\r\n\x1a\n" + b"picture" * 40
WEBP = b"RIFF" + b"\x00\x00\x00\x00" + b"WEBP" + b"picture" * 40
POSTER = "https://image.tmdb.org/t/p/w500/matrix.jpg"
CHUNK = 1_000_000


class _Endless(httpx.SyncByteStream):
    """A body that never ends; ``sent`` counts the chunks read from it."""

    def __init__(self) -> None:
        self.sent = 0

    def __iter__(self):
        while True:
            self.sent += 1
            yield b"x" * CHUNK


def _endless_client(stream: _Endless) -> httpx.Client:
    return httpx.Client(transport=httpx.MockTransport(lambda request: httpx.Response(200, stream=stream)))


def test_an_id_keyed_picture_is_cached_for_an_hour_not_forever(client, fake_tmdb):
    fake_tmdb.bytes["/t/p/w342/matrix.jpg"] = JPEG
    with SessionLocal() as db:
        title_id = seed_title(db, MediaType.film, tmdb_id=603, title="The Matrix", poster_url=POSTER)
    first = client.get(f"/images/titles/{title_id}/poster", params={"size": "w342"})
    second = client.get(f"/images/titles/{title_id}/poster", params={"size": "w342"})  # from the store
    assert first.headers["Cache-Control"] == second.headers["Cache-Control"] == "public, max-age=3600"


def test_a_content_addressed_artwork_stays_immutable(client, fake_tmdb):
    fake_tmdb.bytes["/t/p/w342/poster.jpg"] = JPEG
    response = client.get(f"/images/artwork/{artwork_id_for('/poster.jpg')}", params={"size": "w342"})
    assert response.status_code == 200
    assert response.headers["Cache-Control"] == "public, max-age=31536000, immutable"


def _series(db) -> int:
    return seed_title(db, MediaType.tv_show, tmdb_id=1399, title="Game of Thrones")


def test_a_still_is_refused_before_tmdb_is_asked_when_the_budget_is_spent(client, fake_tmdb, monkeypatch):
    fake_tmdb.json["/tv/1399/season/1"] = SEASON
    fake_tmdb.bytes["/t/p/w300/still1.jpg"] = JPEG
    monkeypatch.setattr(catalog_images, "_fetches", FetchBudget(limit=0, window=3600))
    with SessionLocal() as db:
        title_id = _series(db)
    response = client.get(f"/images/titles/{title_id}/seasons/1/episodes/1/still")
    assert response.status_code == 429
    assert "/tv/1399/season/1" not in fake_tmdb.calls  # the season payload was never asked for
    assert fake_tmdb.image_calls == []


def test_a_film_still_is_404_and_costs_no_budget(client, fake_tmdb, monkeypatch):
    monkeypatch.setattr(catalog_images, "_fetches", FetchBudget(limit=0, window=3600))
    with SessionLocal() as db:
        film = seed_title(db, MediaType.film, tmdb_id=603, title="The Matrix")
    assert client.get(f"/images/titles/{film}/seasons/1/episodes/1/still").status_code == 404


def test_a_picture_past_the_ceiling_is_refused_without_reading_it_all(monkeypatch):
    stream = _Endless()
    monkeypatch.setattr(_picture_sources, "image_http_client", _endless_client(stream))
    with pytest.raises(PictureMissing):
        _picture_sources._download("https://image.tmdb.org/t/p/w500/huge.jpg")
    assert stream.sent <= IMAGE_MAX_BYTES // CHUNK + 2


def test_an_oversized_cover_is_refused_without_reading_it_all(monkeypatch):
    stream = _Endless()
    monkeypatch.setattr(openlibrary_http, "image_http_client", _endless_client(stream))
    with pytest.raises(BodyTooLarge):
        openlibrary_http.cover_bytes(7, "M")
    assert stream.sent <= IMAGE_MAX_BYTES // CHUNK + 2


@pytest.mark.parametrize(
    ("data", "media_type"),
    [(PNG, "image/png"), (WEBP, "image/webp"), (JPEG, "image/jpeg"), (b"not a picture", "application/octet-stream")],
)
def test_the_image_route_sends_the_type_of_the_bytes_it_holds(client, data, media_type):
    digest = "ab" * 32
    path = image_path(digest)
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(data)
    response = client.get(f"/images/{digest}")
    assert response.status_code == 200
    assert response.headers["content-type"] == media_type
    assert response.headers["Cache-Control"] == "public, max-age=31536000, immutable"


def test_a_bad_size_is_refused_before_the_budget_or_tmdb(client, fake_tmdb, monkeypatch):
    fake_tmdb.json["/tv/1399/season/1"] = SEASON
    monkeypatch.setattr(catalog_images, "_fetches", FetchBudget(limit=0, window=3600))
    with SessionLocal() as db:
        title_id = _series(db)
    response = client.get(f"/images/titles/{title_id}/seasons/1/episodes/1/still?size=w999")
    assert response.status_code == 404  # not the 429 a spent budget would give
    assert "/tv/1399/season/1" not in fake_tmdb.calls
    assert fake_tmdb.image_calls == []


def test_an_artwork_past_the_ceiling_is_refused_and_logged(monkeypatch, caplog):
    stream = _Endless()
    monkeypatch.setattr(_picture_sources, "image_http_client", _endless_client(stream))
    artwork_id = artwork_id_for("/huge.jpg")
    with (
        caplog.at_level(logging.INFO, logger="renar_backend.routers._picture_sources"),
        pytest.raises(HTTPException) as refused,
    ):
        _picture_sources.download_artwork(artwork_id, "w500")
    assert refused.value.status_code == 422
    assert "is over" in caplog.text


def test_a_picture_the_catalog_lacks_is_logged_and_remembered(monkeypatch, caplog):
    def missing() -> bytes:
        raise PictureMissing("gone")

    picture = _picture_sources.Picture("tmdb", "w300/gone.jpg", missing)
    with caplog.at_level(logging.INFO, logger="renar_backend.routers.catalog_images"), pytest.raises(HTTPException):
        catalog_images._fetch_and_store(picture, "192.0.2.1")
    assert "remembered as missing" in caplog.text
    assert picture.key in catalog_images._missing
