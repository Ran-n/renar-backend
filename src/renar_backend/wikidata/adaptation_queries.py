#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 05:58:09.692670
Revised: 2026/12/14 04:44:31.917838

The two SPARQL queries behind book <-> screen links (item 75), and what
their rows mean.

Properties, each checked on its Wikidata property page on 2026-12-10:
P144 "based on", P648 "Open Library ID" (a work's id ends in W), P4947
"TMDB movie ID", P4983 "TMDB TV series ID", P361 "part of" and P527 "has
part(s)".

A row's ``match`` is said from the book's side: ``direct`` (the screen work
is based on this book), ``part`` (on a part of it: a film of *The Fellowship
of the Ring* for *The Lord of the Rings*) or ``whole`` (on the whole this
book is part of). Both queries name the same pairs the same way, so a book's
page and a film's page read the same stored rows.

Ids reach a query only after a full-match check (``OL…W``, ``Q…``), so no
text from a request can change a query's shape.
"""

import re

from ..openlibrary.ids import WORK_ID

ITEM_ID = re.compile(r"Q[1-9]\d{0,15}", re.ASCII)
MATCHES = ("direct", "part", "whole")

BASED_ON, OPEN_LIBRARY_ID, TMDB_MOVIE_ID, TMDB_TV_ID = "P144", "P648", "P4947", "P4983"
PART_OF, HAS_PART = "P361", "P527"

# Rows per query. Wikidata cuts a query at this count, so each query is ordered
# (below) and a caller logs when the count is reached: the cut is then the same
# rows on every run, and visibly a cut.
ROW_LIMIT = 200

_SCREENS_OF_BOOK = f"""SELECT DISTINCT ?screen ?movie ?tv ?match WHERE {{
  ?book wdt:{OPEN_LIBRARY_ID} "%(work)s" .
  {{ BIND("direct" AS ?match) ?screen wdt:{BASED_ON} ?book . }}
  UNION {{ BIND("part" AS ?match)
    {{ ?piece wdt:{PART_OF} ?book . }} UNION {{ ?book wdt:{HAS_PART} ?piece . }}
    ?screen wdt:{BASED_ON} ?piece . }}
  UNION {{ BIND("whole" AS ?match)
    {{ ?book wdt:{PART_OF} ?piece . }} UNION {{ ?piece wdt:{HAS_PART} ?book . }}
    ?screen wdt:{BASED_ON} ?piece . }}
  OPTIONAL {{ ?screen wdt:{TMDB_MOVIE_ID} ?movie . }}
  OPTIONAL {{ ?screen wdt:{TMDB_TV_ID} ?tv . }}
  FILTER(BOUND(?movie) || BOUND(?tv))
}} ORDER BY ?screen ?movie ?tv ?match LIMIT {ROW_LIMIT}"""

_BOOKS_OF_SCREEN = f"""SELECT DISTINCT ?work ?match WHERE {{
  {{ BIND("direct" AS ?match) wd:%(item)s wdt:{BASED_ON} ?book . }}
  UNION {{ BIND("part" AS ?match) wd:%(item)s wdt:{BASED_ON} ?piece .
    {{ ?piece wdt:{PART_OF} ?book . }} UNION {{ ?book wdt:{HAS_PART} ?piece . }} }}
  UNION {{ BIND("whole" AS ?match) wd:%(item)s wdt:{BASED_ON} ?piece .
    {{ ?book wdt:{PART_OF} ?piece . }} UNION {{ ?piece wdt:{HAS_PART} ?book . }} }}
  ?book wdt:{OPEN_LIBRARY_ID} ?work .
  FILTER(REGEX(?work, "^OL[0-9]+W$"))
}} ORDER BY ?work ?match LIMIT {ROW_LIMIT}"""


def screens_of_book_query(work_id: str) -> str:
    """The query listing the films and series based on the book ``work_id``."""
    if not WORK_ID.fullmatch(work_id):
        raise ValueError(f"not an Open Library work id: {work_id!r}")
    return _SCREENS_OF_BOOK % {"work": work_id}


def books_of_screen_query(item_id: str) -> str:
    """The query listing the books the Wikidata item ``item_id`` (a film or series) is based on."""
    if not ITEM_ID.fullmatch(item_id):
        raise ValueError(f"not a Wikidata item id: {item_id!r}")
    return _BOOKS_OF_SCREEN % {"item": item_id}


def _tmdb_id(value: object) -> int | None:
    return (
        int(value)
        if isinstance(value, str) and value.isascii() and value.isdigit() and 0 < int(value) <= 2**31 - 1
        else None
    )


def _keep_closest(found: dict, key, match: object) -> None:
    """Record ``match`` for ``key`` unless a closer one (direct, then part,
    then whole) is already there."""
    if match in MATCHES and (key not in found or MATCHES.index(match) < MATCHES.index(found[key])):
        found[key] = match


def screen_rows(rows: list[dict]) -> list[tuple[str, int, str]]:
    """(media_type, tmdb_id, match) of each usable row, each pair once."""
    found: dict[tuple[str, int], str] = {}
    for row in rows:
        for media_type, value in (("film", row.get("movie")), ("tv_show", row.get("tv"))):
            tmdb_id = _tmdb_id(value)
            if tmdb_id is not None:
                _keep_closest(found, (media_type, tmdb_id), row.get("match"))
    return [(media_type, tmdb_id, match) for (media_type, tmdb_id), match in found.items()]


def book_rows(rows: list[dict]) -> list[tuple[str, str]]:
    """(work id, match) of each usable row, each work once."""
    found: dict[str, str] = {}
    for row in rows:
        work = row.get("work")
        if isinstance(work, str) and WORK_ID.fullmatch(work):
            _keep_closest(found, work, row.get("match"))
    return list(found.items())
