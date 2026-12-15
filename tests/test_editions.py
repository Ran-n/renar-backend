#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 06:08:15.726845
Revised: 2026/12/10 19:58:43.680273

A reader's edition of a book (item 76, 85): the guess made when a book is
added (its rule in isolation), the editions list (``/catalog/{id}/editions``,
paged, each edition with its Renar ``edition_id``) and the ISBN lookup
(``/catalog/isbn/{isbn}``). Adding, picking and patching an edition on
``/media`` is in test_editions_media.py.
"""

import httpx
import pytest
from _book_helpers import book_title_id
from _edition_helpers import (
    ALL,
    EDITIONS_PATH,
    SPANISH_NEW,
    SPANISH_NO_PAGES,
    SPANISH_OLD,
    mapped,
    open_library_editions,
    record,
    store_editions,
)

from renar_backend.catalog.editions import guess_edition, ordered_editions
from renar_backend.database import SessionLocal
from renar_backend.image_urls import edition_image_url
from renar_backend.models import Edition
from renar_backend.openlibrary import openlibrary_api

pytestmark = pytest.mark.regression


@pytest.fixture
def library(fake_openlibrary):
    return open_library_editions(fake_openlibrary)


@pytest.fixture
def editions(client, alice, library) -> dict[str, int]:
    return store_editions(client, alice[1])


# ---------- the guess and the order ----------


def test_the_guess_is_the_newest_edition_in_the_language_with_pages():
    rows = mapped(*ALL)
    assert guess_edition(rows, "es")["openlibrary_edition_id"] == "OL3M"
    assert guess_edition(rows, "en")["openlibrary_edition_id"] == "OL1M"


def test_with_none_in_the_language_the_guess_is_the_newest_english_one():
    rows = mapped(*ALL, record("OL7M", pages=300, year=2024, lang="rum"))
    assert guess_edition(rows, "gl")["openlibrary_edition_id"] == "OL1M"
    assert guess_edition(rows, "eo")["openlibrary_edition_id"] == "OL1M"
    assert guess_edition(rows, None)["openlibrary_edition_id"] == "OL1M"


def test_with_no_english_edition_either_there_is_no_guess():
    rows = mapped(SPANISH_OLD, SPANISH_NEW, record("OL7M", pages=300, year=2024, lang="rum"))
    assert guess_edition(rows, "gl") is None
    assert guess_edition(rows, "pt") is None
    english_without_pages = mapped(record("OL8M", year=2020, lang="eng"), record("OL9M", pages=5, lang="fre"))
    assert guess_edition(english_without_pages, "eo") is None


def test_a_cover_breaks_a_tie_and_no_pages_is_no_guess():
    tie = mapped(
        record("OL5M", pages=1, year=2001, lang="eng"), record("OL6M", pages=1, year=2001, lang="eng", cover=7)
    )
    assert guess_edition(tie, "en")["openlibrary_edition_id"] == "OL6M"
    assert guess_edition(tie, "eo")["openlibrary_edition_id"] == "OL6M"
    assert guess_edition(mapped(SPANISH_NO_PAGES), "es") is None
    assert guess_edition([], "es") is None


def test_the_list_puts_the_language_first_then_newest_first():
    order = [e["openlibrary_edition_id"] for e in ordered_editions(mapped(*ALL), "es")]
    assert order == ["OL4M", "OL3M", "OL2M", "OL1M"]


# ---------- the editions list ----------


def test_the_editions_route_pages_by_fifty(client, alice, library):
    many = [record(f"OL{n}M", pages=n, year=1900 + n, lang="spa") for n in range(10, 70)]
    library.json[EDITIONS_PATH] = {"entries": many}
    title_id = book_title_id()
    first = client.get(f"/catalog/{title_id}/editions", params={"language": "es"}, headers=alice[1])
    assert first.status_code == 200, first.text
    assert len(first.json()) == 50
    rest = client.get(f"/catalog/{title_id}/editions", params={"language": "es", "offset": 50}, headers=alice[1])
    with SessionLocal() as db:
        ids = {row.openlibrary_edition_id: row.id for row in db.query(Edition)}
    assert first.json()[0]["edition_id"] == ids["OL69M"]
    assert [e["edition_id"] for e in rest.json()] == [ids[f"OL{n}M"] for n in range(19, 9, -1)]
    assert library.paths().count(EDITIONS_PATH) == 1  # the list is cached
    assert [params for path, params in library.calls if path.endswith(EDITIONS_PATH)] == [{"limit": 1000}]


def test_an_edition_in_the_list_has_its_facts_and_cover(client, alice, library):
    title_id = book_title_id()
    found = client.get(f"/catalog/{title_id}/editions", params={"language": "en"}, headers=alice[1]).json()[0]
    edition_id = found["edition_id"]
    assert found == {
        "edition_id": edition_id,
        "isbn_13": "9780141439518",
        "isbn_10": None,
        "page_count": 432,
        "publisher": "Penguin",
        "publish_year": 2003,
        "language": "eng",
        "poster_url": edition_image_url(edition_id),
    }


def test_the_editions_of_an_unknown_work_are_404(client, alice, fake_openlibrary):
    title_id = book_title_id("OL5W", title="Unknown")
    r = client.get(f"/catalog/{title_id}/editions", headers=alice[1])
    assert r.status_code == 404 and r.json()["detail"] == "Not found"


def test_only_a_book_has_editions(client, alice, library):
    r = client.post("/media", json={"media_type": "film", "title": "Heat"}, headers=alice[1])
    film_id = r.json()["title_id"]
    r = client.get(f"/catalog/{film_id}/editions", headers=alice[1])
    assert r.status_code == 422 and r.json()["detail"] == "Only a book has editions"


def test_the_editions_route_needs_a_user_and_a_good_id(client, alice, library):
    title_id = book_title_id()
    assert client.get(f"/catalog/{title_id}/editions").status_code == 401
    assert client.get("/catalog/0/editions", headers=alice[1]).status_code == 422
    assert client.get(f"/catalog/{title_id}/editions", params={"offset": 1001}, headers=alice[1]).status_code == 422


# ---------- the ISBN lookup ----------


def test_an_isbn_names_its_book_and_edition(client, alice, library, editions):
    r = client.get("/catalog/isbn/0-14-143951-3", headers=alice[1])
    assert r.status_code == 200, r.text
    body = r.json()
    assert body["title"]["id"] == book_title_id() and body["title"]["title"] == "Pride and Prejudice"
    assert body["edition"]["edition_id"] == editions["OL1M"] and body["edition"]["page_count"] == 432


def test_a_bad_isbn_is_422_and_asks_nothing(client, alice, library):
    r = client.get("/catalog/isbn/9780141439519", headers=alice[1])
    assert r.status_code == 422 and r.json()["detail"] == "Not a valid ISBN"
    assert library.calls == []


def test_an_isbn_no_book_has_is_404(client, alice, library):
    r = client.get("/catalog/isbn/9780804429573", headers=alice[1])
    assert r.status_code == 404 and r.json()["detail"] == "No book with that ISBN"


def test_an_isbn_of_an_edition_without_a_work_is_404(client, alice, library):
    library.json["/isbn/9780804429573.json"] = {"key": "/books/OL7M"}
    r = client.get("/catalog/isbn/9780804429573", headers=alice[1])
    assert r.status_code == 404 and r.json()["detail"] == "No book with that ISBN"


def test_an_isbn_lookup_while_open_library_is_down_is_502(client, alice, library):
    library.error = httpx.ConnectError("down")
    r = client.get("/catalog/isbn/9780141439518", headers=alice[1])
    assert r.status_code == 502 and r.json()["detail"] == "The book catalog is unavailable"


def test_an_editions_language_is_its_first_known_one():
    rec = record("OL5M") | {"languages": ["eng", {"key": "/languages/x"}, {"key": "/languages/spa"}]}
    assert openlibrary_api.edition_of(rec)["language"] == "spa"
