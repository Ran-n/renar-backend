#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 06:05:47.417716
Revised: 2026/12/10 06:05:47.417716

ISBNs (item 76): one ISBN is one edition, so Renar keeps every ISBN in one
form, the 13-digit one, digits only. An ISBN-10 becomes its ISBN-13 (978
and a new check digit); hyphens and spaces are dropped; a wrong check digit
is refused before anything is looked up. Pure functions, no I/O.
"""

import re

_SEPARATORS = re.compile(r"[\s-]")
_ISBN10 = re.compile(r"\d{9}[\dX]", re.ASCII)
_ISBN13 = re.compile(r"97[89]\d{10}", re.ASCII)


def _isbn10_ok(isbn: str) -> bool:
    digits = [10 if c == "X" else int(c) for c in isbn]
    return sum((10 - i) * d for i, d in enumerate(digits)) % 11 == 0


def _isbn13_check(first12: str) -> int:
    total = sum((3 if i % 2 else 1) * int(c) for i, c in enumerate(first12))
    return (10 - total % 10) % 10


def normalize_isbn(raw: str) -> str | None:
    """The ISBN-13 of an ISBN-10 or ISBN-13 (hyphens and spaces allowed), or
    None when it isn't one or its check digit is wrong."""
    text = _SEPARATORS.sub("", raw).upper()
    if _ISBN13.fullmatch(text):
        return text if _isbn13_check(text[:12]) == int(text[12]) else None
    if _ISBN10.fullmatch(text) and _isbn10_ok(text):
        first12 = "978" + text[:9]
        return first12 + str(_isbn13_check(first12))
    return None


def clean_isbn10(raw: object) -> str | None:
    """An ISBN-10 as stored (digits and a final X), or None when it isn't a valid one."""
    if not isinstance(raw, str):
        return None
    text = _SEPARATORS.sub("", raw).upper()
    return text if _ISBN10.fullmatch(text) and _isbn10_ok(text) else None
