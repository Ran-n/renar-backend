#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 05:43:17.486198
Revised: 2026/12/21 00:00:46.699211

The book side of ``/catalog`` (items 73, 85): search, trending and popular with
``type=book`` mapped to Renar's shapes (a Renar title id, no supplier id, the
poster as an ``/images/`` URL), details, the 6-hour cache, a covers' fetch
stored once and served from the image store, and an Open Library outage as a
502 "The book catalog is unavailable" with a WARNING log, never an empty list.
"""

import logging

import httpx
import pytest
from _book_helpers import book_title_id, only_result
from _openlibrary_helpers import SEARCH_DOC, WORK, WORK_JSON

from renar_backend.image_urls import title_image_url

pytestmark = pytest.mark.regression

_JPEG = b"\xff\xd8\xff\xe0" + b"cover" * 50
_SEARCH = {"type": "book", "q": " pride ", "language": "es"}


def _candidate(title_id: int) -> dict:
    """A search or trending result of the Pride and Prejudice work, as the catalog answers it."""
    return {
        "id": title_id,
        "type": "book",
        "title": "Pride and Prejudice",
        "year": 1813,
        "poster_url": title_image_url(title_id),
        "overview": None,
        "authors": [{"name": "Jane Austen"}],
        "page_count": 351,
        "vote_average": None,  # a book has no grade from its catalog
        "vote_count": 0,
    }


def test_search_maps_open_library_docs_to_results(client, alice, fake_openlibrary):
    fake_openlibrary.json["/search.json"] = {"docs": [SEARCH_DOC, {"key": "/works/bad"}]}
    r = client.get("/catalog/search", params=_SEARCH | {"q": " pride "}, headers=alice[1])
    assert r.status_code == 200
    assert r.json() == [_candidate(only_result(r.json())["id"])]
    (url, params) = fake_openlibrary.calls[0]
    assert url == "https://openlibrary.org/search.json"
    assert params == {"q": "pride", "fields": params["fields"], "limit": 20, "lang": "es"}
    assert "number_of_pages_median" in params["fields"]


@pytest.mark.parametrize("q", ["", "   "])
def test_an_empty_search_is_422(client, alice, fake_openlibrary, q):
    assert client.get("/catalog/search", params={"type": "book", "q": q}, headers=alice[1]).status_code == 422
    assert fake_openlibrary.calls == []


def test_the_same_search_twice_is_one_request(client, alice, fake_openlibrary):
    fake_openlibrary.json["/search.json"] = {"docs": [SEARCH_DOC]}
    for _ in range(2):
        assert client.get("/catalog/search", params={"type": "book", "q": "pride"}, headers=alice[1]).status_code == 200
    assert len(fake_openlibrary.calls) == 1


@pytest.mark.parametrize(
    ("route", "path"), [("trending", "/trending/daily.json"), ("popular", "/trending/yearly.json")]
)
def test_trending_and_popular_read_their_lists(client, alice, fake_openlibrary, route, path):
    fake_openlibrary.json[path] = {"works": [SEARCH_DOC]}
    r = client.get(f"/catalog/{route}", params={"type": "book"}, headers=alice[1])
    assert r.status_code == 200 and r.json() == [_candidate(only_result(r.json())["id"])]
    assert fake_openlibrary.paths() == [path] and fake_openlibrary.calls[0][1] == {"limit": 20}


@pytest.mark.parametrize("described", [WORK_JSON["description"], WORK_JSON["description"]["value"]])
def test_details_take_either_description_shape(client, alice, fake_openlibrary, described):
    fake_openlibrary.record_work(work={**WORK_JSON, "description": described})
    title_id = only_result(
        client.get("/catalog/search", params={"type": "book", "q": "pride"}, headers=alice[1]).json()
    )["id"]
    r = client.get(f"/catalog/{title_id}", headers=alice[1])
    assert r.status_code == 200
    body = r.json()
    assert (body["id"], body["type"], body["title"], body["authors"]) == (
        title_id,
        "book",
        "Pride and Prejudice",
        [{"name": "Jane Austen"}],
    )
    assert (body["overview"], body["genres"]) == (
        "Pride and Prejudice is an 1813 novel of manners.",
        ["Love stories", "Sisters", "England -- Fiction"],
    )


def test_a_merged_work_answers_with_the_one_it_was_merged_into(client, alice, fake_openlibrary):
    fake_openlibrary.record_work()
    fake_openlibrary.json["/works/OL1W.json"] = {"type": {"key": "/type/redirect"}, "location": f"/works/{WORK}"}
    merged_id = book_title_id("OL1W", title="Pride and Prejudice (old)")
    r = client.get(f"/catalog/{merged_id}", headers=alice[1])
    assert r.status_code == 200 and r.json()["id"] == book_title_id(WORK)


def test_details_without_a_search_doc_use_the_work_itself(client, alice, fake_openlibrary):
    fake_openlibrary.json[f"/works/{WORK}.json"] = WORK_JSON
    fake_openlibrary.json["/search.json"] = {"docs": []}
    title_id = book_title_id()
    body = client.get(f"/catalog/{title_id}", headers=alice[1]).json()
    assert (body["title"], body["authors"], body["poster_url"]) == (
        "Pride and Prejudice",
        [],
        title_image_url(title_id),  # the work's own first cover stands in
    )


def test_a_search_doc_of_another_work_is_ignored(client, alice, fake_openlibrary, caplog):
    fake_openlibrary.json[f"/works/{WORK}.json"] = WORK_JSON
    fake_openlibrary.json["/search.json"] = {"docs": [SEARCH_DOC | {"key": "/works/OL1W", "author_name": ["Nobody"]}]}
    title_id = book_title_id()
    body = client.get(f"/catalog/{title_id}", headers=alice[1]).json()
    assert (body["id"], body["authors"]) == (title_id, [])
    assert "answered work '/works/OL1W'" in caplog.text


def test_an_unknown_work_is_404_and_a_malformed_title_id_422(client, alice, fake_openlibrary):
    assert client.get(f"/catalog/{book_title_id('OL9W', title='Gone')}", headers=alice[1]).status_code == 404
    assert client.get("/catalog/0", headers=alice[1]).status_code == 422
    assert client.get("/catalog/abc", headers=alice[1]).status_code == 422


@pytest.mark.parametrize(
    "failure",
    [{"status": 503}, {"status": 500}, {"error": httpx.ReadTimeout("slow")}, {"error": httpx.ConnectError("down")}],
)
def test_open_library_down_is_502_with_a_warning(client, alice, fake_openlibrary, caplog, failure):
    fake_openlibrary.status = failure.get("status")
    fake_openlibrary.error = failure.get("error")
    with caplog.at_level(logging.WARNING, logger="renar_backend.openlibrary.openlibrary_http"):
        r = client.get("/catalog/search", params={"type": "book", "q": "pride"}, headers=alice[1])
    assert r.status_code == 502 and r.json() == {"detail": "The book catalog is unavailable"}
    assert any("/search.json" in rec.getMessage() for rec in caplog.records if rec.levelno == logging.WARNING)


def test_a_body_that_isnt_a_json_object_is_502(client, alice, fake_openlibrary):
    fake_openlibrary.json["/trending/daily.json"] = ["not", "an", "object"]
    assert client.get("/catalog/trending", params={"type": "book"}, headers=alice[1]).status_code == 502
    fake_openlibrary.bytes["/trending/yearly.json"] = b"<html>"
    assert client.get("/catalog/popular", params={"type": "book"}, headers=alice[1]).status_code == 502


def test_every_book_read_but_pictures_needs_a_user(client, fake_openlibrary):
    title_id = book_title_id()
    for path in ("/catalog/search?type=book&q=x", "/catalog/trending?type=book", "/catalog/popular?type=book"):
        assert client.get(path).status_code == 401, path
    assert client.get(f"/catalog/{title_id}").status_code == 401


def test_an_answer_without_its_list_is_502_not_an_empty_result(client, alice, fake_openlibrary):
    fake_openlibrary.json["/search.json"] = {"numFound": 0}
    r = client.get("/catalog/search", params={"type": "book", "q": "pride"}, headers=alice[1])
    assert r.status_code == 502 and r.json() == {"detail": "The book catalog is unavailable"}
    fake_openlibrary.json["/trending/daily.json"] = {"works": None}
    assert client.get("/catalog/trending", params={"type": "book"}, headers=alice[1]).status_code == 502
