#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 18:51:08.092350
Revised: 2026/12/14 18:58:46.332998

A TheTVDB poster is stored as its whole URL, which is its key in the image
store (ExternalImage.key, String(255)). A longer one is refused at validation
(a 422) so it is never stored and its picture is never broken for everyone.
"""

import pytest
from _catalog_helpers import seed_title
from pydantic import ValidationError

from renar_backend.database import SessionLocal
from renar_backend.models import ExternalImage, MediaType
from renar_backend.schemas.common import POSTER_URL_MAX
from renar_backend.schemas.media import LibraryEntryCreate

pytestmark = pytest.mark.regression

TVDB = "https://artworks.thetvdb.com/"
JPEG = b"\xff\xd8\xff\xe0" + b"picture" * 40


def _tvdb(length: int) -> str:
    return TVDB + "a" * (length - len(TVDB))


def test_the_limit_is_the_image_store_key_length():
    assert ExternalImage.__table__.c.key.type.length == POSTER_URL_MAX


def test_a_tvdb_poster_at_the_limit_is_kept():
    url = _tvdb(POSTER_URL_MAX)
    assert LibraryEntryCreate(media_type=MediaType.book, title="Edge", poster_url=url).poster_url == url


def test_a_tvdb_poster_one_past_the_limit_is_refused():
    with pytest.raises(ValidationError, match="at most 255 characters"):
        LibraryEntryCreate(media_type=MediaType.book, title="Edge", poster_url=_tvdb(POSTER_URL_MAX + 1))


def test_an_unknown_host_past_the_limit_is_still_dropped_not_refused():
    entry = LibraryEntryCreate(media_type=MediaType.book, title="Odd", poster_url="https://example.com/" + "a" * 300)
    assert entry.poster_url is None


def test_the_api_refuses_an_over_long_tvdb_poster_with_a_422(client, alice):
    _, headers = alice
    body = {"media_type": "book", "title": "Long Poster Book", "poster_url": _tvdb(POSTER_URL_MAX + 1)}
    r = client.post("/media", json=body, headers=headers)
    assert r.status_code == 422, r.text


def test_a_stored_tvdb_poster_past_the_key_length_is_404_not_a_failed_store(client, fake_tmdb):
    """A value stored before the check existed: the catalog would answer it, but its key can't be stored."""
    url = _tvdb(POSTER_URL_MAX + 1)
    fake_tmdb.bytes["/" + url.removeprefix(TVDB)] = JPEG  # were it fetched, the store would be tried
    with SessionLocal() as db:
        title_id = seed_title(db, MediaType.tv_show, title="Long Stored", poster_url=url)
    assert client.get(f"/images/titles/{title_id}/poster").status_code == 404
    with SessionLocal() as db:
        assert db.query(ExternalImage).count() == 0
