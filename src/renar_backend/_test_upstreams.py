#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/11 14:23:57.214822
Revised: 2026/12/11 15:31:00.272856

Test-only upstreams for the opt-in test server (_test_server.py, TODO 62-67): Open
Library and Wikidata answer fixed, offline data, so the end-to-end tests are
deterministic and never reach the network. The seam is the two modules' own
httpx clients, so the real mapping code (openlibrary/mapping.py) runs on the
fake answers. Imported only by _test_server.py; the production app never loads it.
"""

import httpx

from . import _test_wikidata
from ._test_images import png_bytes
from .openlibrary import openlibrary_http
from .wikidata import wikidata_http


def _isbn13(base9: str) -> str:
    """A valid ISBN-13 for the 978 prefix and nine digits (the check digit is computed)."""
    first12 = "978" + base9
    total = sum((1 if i % 2 == 0 else 3) * int(digit) for i, digit in enumerate(first12))
    return first12 + str((10 - total % 10) % 10)


# Fixed works. Keys and ids are shaped like Open Library's, and nothing here is a real record.
WORKS = (
    {
        "id": "OL100W",
        "title": "Pride and Prejudice",
        "author": ("OL100A", "Jane Austen"),
        "year": 1813,
        "pages": 432,
        "cover": 1001,
        "description": "A novel of manners about a spirited young woman and the proud gentleman she first refuses.",
        "subjects": ["Fiction", "Love stories"],
    },
    {
        "id": "OL200W",
        "title": "The Hobbit",
        "author": ("OL200A", "J. R. R. Tolkien"),
        "year": 1937,
        "pages": 310,
        "cover": 1002,
        "description": "A hobbit is asked to help thirteen dwarves reclaim their mountain.",
        "subjects": ["Fantasy", "Adventure"],
    },
    {
        "id": "OL300W",
        "title": "Dune",
        "author": ("OL300A", "Frank Herbert"),
        "year": 1965,
        "pages": 412,
        "cover": 1003,
        "description": "A desert planet, a spice, and the son of a noble house who must survive it.",
        "subjects": ["Science fiction"],
    },
)

EDITIONS = (
    {
        "id": "OL100M",
        "work": "OL100W",
        "isbn13": _isbn13("014143951"),
        "pages": 480,
        "publisher": "Penguin Classics",
        "date": "2003",
        "language": "eng",
        "cover": 1011,
    },
    {
        "id": "OL101M",
        "work": "OL100W",
        "isbn13": _isbn13("048629000"),
        "pages": 279,
        "publisher": "Dover Publications",
        "date": "1995",
        "language": "eng",
        "cover": None,
    },
    {
        "id": "OL200M",
        "work": "OL200W",
        "isbn13": _isbn13("061826000"),
        "pages": 310,
        "publisher": "Allen & Unwin",
        "date": "1937",
        "language": "eng",
        "cover": 1002,
    },
    {
        "id": "OL300M",
        "work": "OL300W",
        "isbn13": _isbn13("441172719"),
        "pages": 412,
        "publisher": "Ace Books",
        "date": "1990",
        "language": "eng",
        "cover": 1003,
    },
)


def _work(work_id: str) -> dict | None:
    return next((w for w in WORKS if w["id"] == work_id), None)


def _search_doc(work: dict) -> dict:
    name, author_key = work["author"][1], work["author"][0]
    return {
        "key": f"/works/{work['id']}",
        "title": work["title"],
        "author_name": [name],
        "author_key": [author_key],
        "first_publish_year": work["year"],
        "cover_i": work["cover"],
        "number_of_pages_median": work["pages"],
        "language": ["eng"],
    }


def _work_record(work: dict) -> dict:
    return {
        "key": f"/works/{work['id']}",
        "title": work["title"],
        "description": {"type": "/type/text", "value": work["description"]},
        "subjects": work["subjects"],
        "covers": [work["cover"]],
        "type": {"key": "/type/work"},
    }


def _edition_record(edition: dict) -> dict:
    record = {
        "key": f"/books/{edition['id']}",
        "isbn_13": [edition["isbn13"]],
        "number_of_pages": edition["pages"],
        "publishers": [edition["publisher"]],
        "publish_date": edition["date"],
        "languages": [{"key": f"/languages/{edition['language']}"}],
        "works": [{"key": f"/works/{edition['work']}"}],
    }
    if edition["cover"] is not None:
        record["covers"] = [edition["cover"]]
    return record


def _search(params: dict) -> httpx.Response:
    query = str(params.get("q", ""))
    if query.startswith("key:/works/"):
        found = [w for w in WORKS if f"key:/works/{w['id']}" == query]
    else:
        found = [w for w in WORKS if query.lower() in w["title"].lower()]
    return _json({"numFound": len(found), "docs": [_search_doc(w) for w in found]})


def _work_route(rest: str) -> httpx.Response:
    work_id, _, tail = rest.partition("/")
    work = _work(work_id.removesuffix(".json"))
    if work is None:
        return _missing()
    if tail == "editions.json":
        entries = [_edition_record(e) for e in EDITIONS if e["work"] == work["id"]]
        return _json({"entries": entries})
    if tail:
        return _missing()
    return _json(_work_record(work))


def _book_route(rest: str) -> httpx.Response:
    edition = next((e for e in EDITIONS if f"{e['id']}.json" == rest), None)
    return _json(_edition_record(edition)) if edition else _missing()


def _isbn_route(rest: str) -> httpx.Response:
    edition = next((e for e in EDITIONS if e["isbn13"] == rest.removesuffix(".json")), None)
    return _json(_edition_record(edition)) if edition else _missing()


def _cover(path: str) -> httpx.Response:
    # /b/id/{cover_id}-{S|M|L}.jpg, the shape Open Library's covers host uses
    name = path.removeprefix("/b/id/")
    cover_id, _, rest = name.partition("-")
    known = {w["cover"] for w in WORKS} | {e["cover"] for e in EDITIONS if e["cover"] is not None}
    if not cover_id.isdigit() or int(cover_id) not in known or rest not in ("S.jpg", "M.jpg", "L.jpg"):
        return _missing()
    return httpx.Response(200, content=png_bytes(int(cover_id)), headers={"content-type": "image/png"})


def _json(body: dict) -> httpx.Response:
    return httpx.Response(200, json=body)


def _missing() -> httpx.Response:
    return httpx.Response(404, text="Not found")


def _open_library(request: httpx.Request) -> httpx.Response:
    path = request.url.path
    if path == "/search.json":
        return _search(dict(request.url.params))
    if path in ("/trending/daily.json", "/trending/yearly.json"):
        return _json({"works": [_search_doc(w) for w in WORKS]})
    if path.startswith("/works/"):
        return _work_route(path.removeprefix("/works/"))
    if path.startswith("/books/"):
        return _book_route(path.removeprefix("/books/"))
    if path.startswith("/isbn/"):
        return _isbn_route(path.removeprefix("/isbn/"))
    return _missing()


def handle(request: httpx.Request) -> httpx.Response:
    """Answers one request to Open Library, its covers host or Wikidata; anything else is a 404."""
    if request.url.host == "query.wikidata.org":
        return _test_wikidata.handle(request)
    if request.url.host == "covers.openlibrary.org":
        return _cover(request.url.path)
    return _open_library(request)


def install() -> None:
    """Send Open Library and Wikidata requests of this process to the fixed answers above."""
    openlibrary_http.http_client = httpx.Client(transport=httpx.MockTransport(handle), follow_redirects=True)
    openlibrary_http.image_http_client = httpx.Client(transport=httpx.MockTransport(handle), follow_redirects=True)
    wikidata_http.http_client = httpx.Client(transport=httpx.MockTransport(_test_wikidata.handle))
