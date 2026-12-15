#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/11 09:00:00.000000
Revised: 2026/12/11 14:33:18.071246

The test-only Open Library and Wikidata answers (renar_backend/_test_upstreams.py, TODO 62-67): the
real Open Library client and mapping run on them, offline and deterministic, so the end-to-end book
tests never reach the network. Also checks the public cover route the book answers point at.
"""

import httpx
import pytest

from renar_backend import _test_upstreams
from renar_backend.openlibrary import openlibrary_api, openlibrary_http
from renar_backend.openlibrary.openlibrary_http import OpenLibraryNotFound
from renar_backend.wikidata import wikidata_http

PNG_MAGIC = b"\x89PNG\r\n\x1a\n"


@pytest.fixture
def fixed_upstreams(monkeypatch):
    """Open Library and Wikidata clients answering from _test_upstreams, as the test server installs them."""
    monkeypatch.setattr(
        openlibrary_http, "http_client", httpx.Client(transport=httpx.MockTransport(_test_upstreams.handle))
    )
    monkeypatch.setattr(
        openlibrary_http, "image_http_client", httpx.Client(transport=httpx.MockTransport(_test_upstreams.handle))
    )
    monkeypatch.setattr(
        wikidata_http, "http_client", httpx.Client(transport=httpx.MockTransport(_test_upstreams.handle))
    )
    monkeypatch.setattr("renar_backend.upstream_retry.time.sleep", lambda s: None)
    # a cache from an earlier test must not answer for these fixed data
    monkeypatch.setattr(openlibrary_http, "_cache", openlibrary_http.TTLCache(ttl_seconds=60, max_entries=64))


def test_search_finds_a_fixed_work_with_a_public_cover(fixed_upstreams):
    found = openlibrary_api.search("pride", "en")
    assert [c["title"] for c in found] == ["Pride and Prejudice"]
    assert found[0]["poster_url"] == "/images/covers/1001?size=w342"
    assert found[0]["authors"][0]["name"] == "Jane Austen"


def test_search_with_no_match_is_empty(fixed_upstreams):
    assert openlibrary_api.search("zzz no such book", "en") == []


def test_trending_lists_the_fixed_works(fixed_upstreams):
    titles = [c["title"] for c in openlibrary_api.trending("daily")]
    assert titles == ["Pride and Prejudice", "The Hobbit", "Dune"]


def test_work_details_carry_the_description(fixed_upstreams):
    details = openlibrary_api.work("OL200W")
    assert details["title"] == "The Hobbit"
    assert "thirteen dwarves" in details["overview"]
    assert details["genres"] == ["Fantasy", "Adventure"]


def test_an_unknown_work_is_not_found(fixed_upstreams):
    with pytest.raises(OpenLibraryNotFound):
        openlibrary_api.work("OL999999W")


def test_editions_of_a_work_are_listed(fixed_upstreams):
    editions = openlibrary_api.editions("OL100W")
    assert {e["openlibrary_edition_id"] for e in editions} == {"OL100M", "OL101M"}
    assert all(e["isbn_13"] for e in editions)


def test_an_isbn_names_its_edition(fixed_upstreams):
    isbn = next(e["isbn_13"] for e in openlibrary_api.editions("OL300W"))
    edition = openlibrary_api.edition_by_isbn(isbn)
    assert edition["openlibrary_edition_id"] == "OL300M"
    assert edition["page_count"] == 412


def test_an_unknown_isbn_is_not_found(fixed_upstreams):
    with pytest.raises(OpenLibraryNotFound):
        openlibrary_api.edition_by_isbn("9780000000002")


def test_a_fixed_cover_is_a_png(fixed_upstreams):
    assert openlibrary_api.cover(1001, "M").startswith(PNG_MAGIC)


def test_a_cover_that_is_not_fixed_is_not_found(fixed_upstreams):
    with pytest.raises(OpenLibraryNotFound):
        openlibrary_api.cover(5, "M")


def test_wikidata_links_no_screen_to_these_books(fixed_upstreams):
    assert wikidata_http.sparql("SELECT ?x WHERE { ?x ?y ?z }") == []


def test_the_public_cover_route_serves_the_fixed_cover(client, fixed_upstreams):
    r = client.get("/images/covers/1001", params={"size": "w342"})
    assert r.status_code == 200
    assert r.content.startswith(PNG_MAGIC)


def test_the_public_cover_route_refuses_an_unknown_size(client, fixed_upstreams):
    assert client.get("/images/covers/1001", params={"size": "w999"}).status_code == 404
