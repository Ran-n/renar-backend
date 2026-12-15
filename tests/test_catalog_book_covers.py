#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 19:55:02.268548
Revised: 2026/12/14 03:18:59.433220

The book covers on ``/images/titles/{id}/poster`` (items 73, 85): a cover
fetched from Open Library once and then served from the image store, a size
the API doesn't hand out, a missing cover remembered, an oversized cover not
stored, and the per-IP budget for new pictures.
"""

import pytest
from _book_helpers import book_title_id, only_result
from _edition_helpers import ENGLISH
from _openlibrary_helpers import SEARCH_DOC, WORK

from renar_backend.database import SessionLocal
from renar_backend.models import ExternalImage
from renar_backend.routers import catalog_images

pytestmark = pytest.mark.regression

_JPEG = b"\xff\xd8\xff\xe0" + b"cover" * 50


def _search_stores_cover(client, alice, fake_openlibrary, *, cover_id: int = 14348537) -> int:
    """Search once so the work's stub has its cover (in the stored form), and return its title id."""
    fake_openlibrary.json["/search.json"] = {"docs": [SEARCH_DOC | {"cover_i": cover_id}]}
    body = client.get("/catalog/search", params={"type": "book", "q": "pride"}, headers=alice[1]).json()
    return only_result(body)["id"]


def test_a_cover_is_fetched_once_then_served_from_the_store(client, alice, fake_openlibrary):
    fake_openlibrary.bytes["/b/id/14348537-M.jpg"] = _JPEG
    title_id = _search_stores_cover(client, alice, fake_openlibrary)
    first = client.get(f"/images/titles/{title_id}/poster")
    second = client.get(f"/images/titles/{title_id}/poster?size=w342")
    assert first.status_code == second.status_code == 200
    assert first.content == second.content == _JPEG
    covers = [params for url, params in fake_openlibrary.calls if "/b/id/" in url]
    assert len(covers) == 1 and covers[0] == {"default": "false"}
    with SessionLocal() as db:
        assert [(r.source, r.key) for r in db.query(ExternalImage)] == [("openlibrary", "14348537-M")]


@pytest.mark.parametrize("size", ["XL", "M", "W500"])
def test_a_size_the_api_does_not_hand_out_is_404(client, alice, fake_openlibrary, size):
    title_id = _search_stores_cover(client, alice, fake_openlibrary)
    assert client.get(f"/images/titles/{title_id}/poster?size={size}").status_code == 404


def test_a_missing_cover_is_404_and_remembered(client, alice, fake_openlibrary):
    title_id = _search_stores_cover(client, alice, fake_openlibrary, cover_id=5)
    catalog_images._missing.clear()
    assert client.get(f"/images/titles/{title_id}/poster").status_code == 404
    assert client.get(f"/images/titles/{title_id}/poster").status_code == 404
    assert len([url for url, _ in fake_openlibrary.calls if "/b/id/" in url]) == 1


def test_an_oversized_cover_is_not_stored(client, alice, fake_openlibrary, monkeypatch):
    monkeypatch.setattr("renar_backend.http_body.IMAGE_MAX_BYTES", 10)
    fake_openlibrary.bytes["/b/id/7-M.jpg"] = _JPEG
    title_id = _search_stores_cover(client, alice, fake_openlibrary, cover_id=7)
    assert client.get(f"/images/titles/{title_id}/poster").status_code == 404
    with SessionLocal() as db:
        assert db.query(ExternalImage).count() == 0


def test_the_cover_budget_runs_out_with_429(client, alice, fake_openlibrary, monkeypatch):
    title_id = _search_stores_cover(client, alice, fake_openlibrary, cover_id=8)
    monkeypatch.setattr(catalog_images._fetches, "take", lambda ip: False)
    r = client.get(f"/images/titles/{title_id}/poster")
    assert r.status_code == 429 and r.headers["Retry-After"] == "600"


def test_an_editions_cover_is_fetched_once_and_served_from_the_store(client, alice, fake_openlibrary):
    fake_openlibrary.record_work()
    fake_openlibrary.json[f"/works/{WORK}/editions.json"] = {"entries": [ENGLISH]}
    fake_openlibrary.bytes["/b/id/8091016-M.jpg"] = _JPEG
    (edition,) = client.get(f"/catalog/{book_title_id()}/editions", headers=alice[1]).json()
    assert edition["poster_url"] == f"/images/editions/{edition['edition_id']}?size=w342"
    r = client.get(edition["poster_url"])
    assert r.status_code == 200 and r.content == _JPEG
    with SessionLocal() as db:
        assert [(row.source, row.key) for row in db.query(ExternalImage)] == [("openlibrary", "8091016-M")]
