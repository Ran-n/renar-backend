#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 20:38:09.274931
Revised: 2026/12/10 22:01:36.921913

The ISBN lookup and a book's editions (item 76, 85): an edition is stored when
it is listed or named, so it has the Renar ``edition_id`` the API shows.
"""

import pytest
from _catalog_helpers import seed_title
from _openlibrary_helpers import WORK

from renar_backend.database import SessionLocal
from renar_backend.models import Edition, MediaType

pytestmark = pytest.mark.regression

ISBN = "9780141439518"
EDITION = {
    "key": "/books/OL7353617M",
    "title": "Pride and Prejudice",
    "isbn_13": [ISBN],
    "number_of_pages": 279,
    "publishers": ["Penguin Classics"],
    "publish_date": "March 2003",
    "languages": [{"key": "/languages/eng"}],
    "covers": [8231856],
    "works": [{"key": f"/works/{WORK}"}],
}


def test_an_isbn_names_the_book_and_stores_its_edition(client, alice, fake_openlibrary):
    fake_openlibrary.record_work()
    fake_openlibrary.json[f"/isbn/{ISBN}.json"] = EDITION
    r = client.get(f"/catalog/isbn/{ISBN}", params={"language": "en"}, headers=alice[1])
    assert r.status_code == 200, r.text
    body = r.json()
    assert body["title"]["type"] == "book" and body["title"]["title"] == "Pride and Prejudice"
    edition = body["edition"]
    assert (edition["isbn_13"], edition["page_count"], edition["publisher"]) == (ISBN, 279, "Penguin Classics")
    assert (edition["publish_year"], edition["language"]) == (2003, "eng")
    assert edition["poster_url"] == f"/images/editions/{edition['edition_id']}?size=w342"
    with SessionLocal() as db:
        row = db.get(Edition, edition["edition_id"])
        assert row is not None and row.openlibrary_edition_id == "OL7353617M"
    assert "OL7353617M" not in r.text


def test_an_isbn_with_a_bad_check_digit_is_422_before_any_request(client, alice, fake_openlibrary):
    r = client.get("/catalog/isbn/9780141439519", headers=alice[1])
    assert (r.status_code, r.json()["detail"]) == (422, "Not a valid ISBN")
    assert fake_openlibrary.calls == []


def test_an_isbn_no_book_has_is_404(client, alice, fake_openlibrary):
    r = client.get(f"/catalog/isbn/{ISBN}", headers=alice[1])
    assert (r.status_code, r.json()["detail"]) == (404, "No book with that ISBN")


def test_an_isbn_whose_edition_has_no_work_is_404(client, alice, fake_openlibrary):
    fake_openlibrary.json[f"/isbn/{ISBN}.json"] = EDITION | {"works": []}
    r = client.get(f"/catalog/isbn/{ISBN}", headers=alice[1])
    assert r.status_code == 404


def test_editions_are_a_page_stored_with_their_renar_ids(client, alice, fake_openlibrary):
    fake_openlibrary.record_work()
    fake_openlibrary.json[f"/works/{WORK}/editions.json"] = {"entries": [EDITION, {"key": "/bad"}]}
    with SessionLocal() as db:
        title_id = seed_title(db, MediaType.book, openlibrary_work_id=WORK, title="Pride and Prejudice")
    r = client.get(f"/catalog/{title_id}/editions", params={"language": "en"}, headers=alice[1])
    assert r.status_code == 200, r.text
    [row] = r.json()
    assert row["edition_id"] > 0 and row["isbn_13"] == ISBN
    again = client.get(f"/catalog/{title_id}/editions", params={"language": "en"}, headers=alice[1]).json()
    assert again[0]["edition_id"] == row["edition_id"]  # stored once, the same id


def test_an_edition_page_past_the_last_is_empty(client, alice, fake_openlibrary):
    fake_openlibrary.record_work()
    fake_openlibrary.json[f"/works/{WORK}/editions.json"] = {"entries": [EDITION]}
    with SessionLocal() as db:
        title_id = seed_title(db, MediaType.book, openlibrary_work_id=WORK, title="Pride and Prejudice")
    assert client.get(f"/catalog/{title_id}/editions", params={"offset": 50}, headers=alice[1]).json() == []


def test_editions_of_a_work_with_none_are_404(client, alice, fake_openlibrary):
    with SessionLocal() as db:
        title_id = seed_title(db, MediaType.book, openlibrary_work_id="OL9W", title="Nothing")
    assert client.get(f"/catalog/{title_id}/editions", headers=alice[1]).status_code == 404


def test_editions_of_a_film_are_422(client, alice, fake_tmdb):
    with SessionLocal() as db:
        title_id = seed_title(db, MediaType.film, tmdb_id=603, title="The Matrix")
    r = client.get(f"/catalog/{title_id}/editions", headers=alice[1])
    assert (r.status_code, r.json()["detail"]) == (422, "Only a book has editions")
