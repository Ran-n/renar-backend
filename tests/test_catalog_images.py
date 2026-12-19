#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 20:38:09.257853
Revised: 2026/12/20 00:22:55.669891

The ``/images/`` routes of the catalog (item 85): a title's poster, backdrop
and episode still, a person's photo, an artwork picked from the catalog and an
edition's cover. Each is public; each picture is fetched once from its catalog
and then served from the image store; a merged title's old id serves its
survivor's picture; a size outside the list is a 404 before any fetch.
"""

import httpx
import pytest
from _catalog_helpers import seed_title
from _openlibrary_helpers import WORK
from sqlalchemy import select

from renar_backend.catalog.title_merge import merge_titles
from renar_backend.database import SessionLocal
from renar_backend.models import ExternalImage, MediaType, Title

pytestmark = pytest.mark.regression

JPEG = b"\xff\xd8\xff\xe0" + b"picture" * 40
POSTER = "https://image.tmdb.org/t/p/w500/matrix.jpg"
COVER_ID = 14348537


def _film(db, poster: str | None = POSTER) -> int:
    return seed_title(db, MediaType.film, tmdb_id=603, title="The Matrix", poster_url=poster)


def test_a_film_poster_is_fetched_once_then_served_from_the_store(client, fake_tmdb):
    fake_tmdb.bytes["/t/p/w342/matrix.jpg"] = JPEG
    with SessionLocal() as db:
        title_id = _film(db)
    first = client.get(f"/images/titles/{title_id}/poster", params={"size": "w342"})
    assert first.status_code == 200 and first.content == JPEG
    assert first.headers["Cache-Control"].startswith("public, max-age=")
    second = client.get(f"/images/titles/{title_id}/poster", params={"size": "w342"})
    assert second.content == JPEG
    assert fake_tmdb.image_calls == ["/t/p/w342/matrix.jpg"]  # the second answer came from the store


def test_the_default_poster_size_is_w342(client, fake_tmdb):
    fake_tmdb.bytes["/t/p/w342/matrix.jpg"] = JPEG
    with SessionLocal() as db:
        title_id = _film(db)
    assert client.get(f"/images/titles/{title_id}/poster").content == JPEG


def test_a_picture_the_catalog_lacks_is_404_and_asked_once(client, fake_tmdb):
    with SessionLocal() as db:
        title_id = _film(db)
    for _ in range(3):
        assert client.get(f"/images/titles/{title_id}/poster").status_code == 404
    assert fake_tmdb.image_calls == ["/t/p/w342/matrix.jpg"]


def test_a_title_with_no_poster_is_404_without_a_request(client, fake_tmdb):
    with SessionLocal() as db:
        title_id = _film(db, poster=None)
    assert client.get(f"/images/titles/{title_id}/poster").status_code == 404
    assert fake_tmdb.image_calls == []


def test_an_unknown_title_is_404(client, fake_tmdb):
    assert client.get("/images/titles/999999/poster").status_code == 404


@pytest.mark.parametrize("size", ["w999", "W500", "large"])
def test_a_size_outside_the_list_is_404_before_any_request(client, fake_tmdb, size):
    with SessionLocal() as db:
        title_id = _film(db)
    assert client.get(f"/images/titles/{title_id}/poster", params={"size": size}).status_code == 404
    assert fake_tmdb.image_calls == []


def test_a_backdrop_is_the_films_backdrop(client, fake_tmdb):
    fake_tmdb.bytes["/t/p/w780/bg.jpg"] = JPEG
    with SessionLocal() as db:
        title_id = seed_title(
            db,
            MediaType.film,
            tmdb_id=603,
            title="The Matrix",
            poster_url=None,
        )
        db.get(Title, title_id).backdrop_url = "https://image.tmdb.org/t/p/w780/bg.jpg"
        db.commit()
    assert client.get(f"/images/titles/{title_id}/backdrop").content == JPEG


def test_an_open_library_outage_is_asked_again_not_remembered_as_missing(client, fake_openlibrary):
    """A cover Open Library failed to answer is a 404 now, and fetched on the next ask (item 8)."""
    cover = COVER_ID + 1  # a cover no other test asked for: the missing-picture memory is module state
    with SessionLocal() as db:
        title_id = seed_title(
            db,
            MediaType.book,
            openlibrary_work_id=WORK,
            title="Pride",
            poster_url=f"/books/cover/{cover}?size=M",
        )
    fake_openlibrary.status = 503
    assert client.get(f"/images/titles/{title_id}/poster", params={"size": "w342"}).status_code == 404
    fake_openlibrary.status = None
    fake_openlibrary.bytes[f"/b/id/{cover}-L.jpg"] = JPEG
    again = client.get(f"/images/titles/{title_id}/poster", params={"size": "w342"})
    assert (again.status_code, again.content) == (200, JPEG)


def test_a_book_cover_is_served_from_open_library(client, fake_openlibrary):
    fake_openlibrary.bytes[f"/b/id/{COVER_ID}-L.jpg"] = JPEG
    with SessionLocal() as db:
        title_id = seed_title(
            db,
            MediaType.book,
            openlibrary_work_id=WORK,
            title="Pride",
            poster_url=f"/books/cover/{COVER_ID}?size=M",
        )
    r = client.get(f"/images/titles/{title_id}/poster", params={"size": "w342"})
    assert r.status_code == 200 and r.content == JPEG
    assert fake_openlibrary.paths() == [f"/b/id/{COVER_ID}-L.jpg"]


@pytest.mark.parametrize("size", ["w300", "w342", "w500", "w780"])
def test_a_book_cover_wider_than_the_medium_one_is_the_large_cover(client, fake_openlibrary, size):
    fake_openlibrary.bytes[f"/b/id/{COVER_ID}-L.jpg"] = JPEG
    with SessionLocal() as db:
        title_id = seed_title(
            db,
            MediaType.book,
            openlibrary_work_id=WORK,
            title="Pride",
            poster_url=f"/books/cover/{COVER_ID}?size=M",
        )
    assert client.get(f"/images/titles/{title_id}/poster", params={"size": size}).content == JPEG


@pytest.mark.parametrize("size", ["w92", "w154", "w185"])
def test_a_small_book_cover_is_the_medium_one_never_the_tiny_one(client, fake_openlibrary, size):
    fake_openlibrary.bytes[f"/b/id/{COVER_ID}-M.jpg"] = JPEG
    with SessionLocal() as db:
        title_id = seed_title(
            db,
            MediaType.book,
            openlibrary_work_id=WORK,
            title="Pride",
            poster_url=f"/books/cover/{COVER_ID}?size=M",
        )
    assert client.get(f"/images/titles/{title_id}/poster", params={"size": size}).content == JPEG


def test_a_tvdb_poster_is_served_from_its_own_host(client, fake_tmdb):
    url = "https://artworks.thetvdb.com/banners/posters/1.jpg"
    fake_tmdb.bytes["/banners/posters/1.jpg"] = JPEG
    with SessionLocal() as db:
        title_id = seed_title(db, MediaType.tv_show, title="Tvdb Only", poster_url=url)
    assert client.get(f"/images/titles/{title_id}/poster").content == JPEG


def test_a_stored_poster_of_no_known_host_is_404(client, fake_tmdb):
    with SessionLocal() as db:
        title_id = seed_title(db, MediaType.film, title="Odd", poster_url="https://example.com/x.jpg")
    assert client.get(f"/images/titles/{title_id}/poster").status_code == 404


def test_the_catalog_out_of_reach_is_502_naming_the_image_catalog(client, fake_tmdb):
    fake_tmdb.down = True
    with SessionLocal() as db:
        title_id = _film(db)
    r = client.get(f"/images/titles/{title_id}/poster")
    assert (r.status_code, r.json()["detail"]) == (502, "The image catalog is unavailable")


def test_a_merged_titles_old_id_serves_its_survivors_poster(client, fake_tmdb):
    fake_tmdb.bytes["/t/p/w342/matrix.jpg"] = JPEG
    with SessionLocal() as db:
        loser = db.get(Title, _film(db))
        winner = db.get(Title, seed_title(db, MediaType.film, tmdb_id=604, title="Reloaded", poster_url=POSTER))
        loser_id, winner_id = loser.id, winner.id
        merge_titles(db, loser=loser, winner=winner)
        db.commit()
    assert client.get(f"/images/titles/{loser_id}/poster").content == JPEG
    assert winner_id != loser_id


def test_stored_pictures_are_keyed_by_their_catalog_file(client, fake_tmdb):
    fake_tmdb.bytes["/t/p/w342/matrix.jpg"] = JPEG
    with SessionLocal() as db:
        title_id = _film(db)
    client.get(f"/images/titles/{title_id}/poster")
    with SessionLocal() as db:
        keys = db.scalars(select(ExternalImage.key)).all()
    assert "w342/matrix.jpg" in keys


def test_a_body_cut_off_mid_read_is_a_502_not_a_missing_picture(client, fake_tmdb, monkeypatch):
    from renar_backend.routers import _picture_sources

    def cut(request):
        raise httpx.ReadError("cut", request=request)

    monkeypatch.setattr(_picture_sources.image_http_client, "_transport", httpx.MockTransport(cut))
    with SessionLocal() as db:
        title_id = _film(db)
    assert client.get(f"/images/titles/{title_id}/poster").status_code == 502
