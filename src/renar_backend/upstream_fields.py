#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/15 10:30:38.159151
Revised: 2026/12/15 15:49:28.733209

Typed readers for the fields of an upstream answer (TMDB, Wikidata) that a sync writes onto our
rows. An answer is parsed as JSON, so any field can hold a value of the
wrong type. Each reader returns the value when it has the type the column
takes and None (or an empty container) otherwise, so one malformed field is
skipped instead of failing the whole sync with a 500.
"""

MAX_COUNT = 2**31 - 1  # the largest value an integer column holds
# a show's season count or number past any real show is not believed: it would bound a loop of requests
SEASONS_MAX = 500


def text_of(value: object, limit: int | None = None) -> str | None:
    """The stripped text of ``value``, cut to ``limit`` characters; None when it is not text or is blank."""
    if not isinstance(value, str):
        return None
    text = value.strip()[:limit] if limit is not None else value.strip()
    return text or None


def count_of(value: object, limit: int = MAX_COUNT) -> int | None:
    """``value`` when it is a whole number from 0 to ``limit`` (bools excluded), else None."""
    if isinstance(value, bool) or not isinstance(value, int):
        return None
    return value if 0 <= value <= limit else None


def fits(text: str | None, limit: int) -> str | None:
    """``text`` when it fits a column of ``limit`` characters, else None (a longer value is never stored)."""
    return text if text is not None and len(text) <= limit else None


def dict_of(value: object) -> dict:
    """``value`` when it is an object, else an empty one."""
    return value if isinstance(value, dict) else {}


def items_of(value: object) -> list:
    """``value`` when it is a list, else an empty one."""
    return value if isinstance(value, list) else []


def dicts_of(value: object) -> list[dict]:
    """The objects of ``value`` when it is a list; anything else is left out."""
    return [item for item in items_of(value) if isinstance(item, dict)]
