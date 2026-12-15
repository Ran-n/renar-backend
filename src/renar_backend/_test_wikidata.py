#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/11 14:46:45.652993
Revised: 2026/12/11 15:31:00.306029

Test-only Wikidata answers (_test_upstreams.py, TODO 65): the two adaptation queries of
wikidata/adaptation_queries.py answered for the fixed book and screen links, offline. Test-only: the production
app never loads this module.
"""

import re

import httpx

# The screens based on each fixed work, as (TMDB kind, TMDB id, Wikidata item). Their TMDB records are in _test_tmdb.
SCREEN_LINKS = {"OL100W": (("movie", 900101, "Q900101"), ("tv", 900301, "Q900301"))}
BOOK_OF_ITEM = {item: work for work, screens in SCREEN_LINKS.items() for _kind, _tmdb, item in screens}
_SCREENS_QUERY = re.compile(r'wdt:P648 "(OL\d+W)"')  # books -> screens: the work's Open Library id is in the query
_BOOKS_QUERY = re.compile(r"wd:(Q\d+) wdt:P144 \?book")  # screens -> books: the screen's item is in the query


def _json(body: dict) -> httpx.Response:
    return httpx.Response(200, json=body)


def _cell(value: object) -> dict:
    return {"type": "literal", "value": str(value)}


def _screen_rows(work: str) -> list[dict]:
    rows = []
    for kind, tmdb_id, item in SCREEN_LINKS.get(work, ()):
        row = {"screen": {"type": "uri", "value": f"http://www.wikidata.org/entity/{item}"}, "match": _cell("direct")}
        row[kind] = _cell(tmdb_id)
        rows.append(row)
    return rows


def _book_rows(item: str) -> list[dict]:
    work = BOOK_OF_ITEM.get(item)
    return [{"work": _cell(work), "match": _cell("direct")}] if work else []


def handle(request: httpx.Request) -> httpx.Response:
    """The two adaptation queries of wikidata/adaptation_queries.py, answered for the fixed links; any other query
    gets no rows, as Wikidata gives for an unlinked work."""
    query = request.url.params.get("query", "")
    rows: list[dict] = []
    if match := _SCREENS_QUERY.search(query):
        rows = _screen_rows(match.group(1))
    elif match := _BOOKS_QUERY.search(query):
        rows = _book_rows(match.group(1))
    return _json({"head": {"vars": []}, "results": {"bindings": rows}})
