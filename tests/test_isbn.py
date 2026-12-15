#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 06:08:15.694603
Revised: 2026/12/10 06:27:23.959275

ISBNs (item 76): every ISBN is kept as its 13 digits; an ISBN-10 becomes its
ISBN-13, hyphens and spaces go, a lowercase x is an X, and a wrong check
digit or a wrong length is no ISBN at all.
"""

import pytest

from renar_backend.catalog.isbn import clean_isbn10, normalize_isbn

pytestmark = pytest.mark.regression


@pytest.mark.parametrize(
    ("raw", "isbn_13"),
    [
        ("9780141439518", "9780141439518"),
        ("978-0-14-143951-8", "9780141439518"),
        ("978 0 14 143951 8", "9780141439518"),
        ("0141439513", "9780141439518"),
        ("0-14-143951-3", "9780141439518"),
        ("080442957X", "9780804429573"),
        ("080442957x", "9780804429573"),
        ("979-10-90636-07-1", "9791090636071"),
    ],
)
def test_an_isbn_is_its_13_digits(raw, isbn_13):
    assert normalize_isbn(raw) == isbn_13


@pytest.mark.parametrize(
    "raw",
    [
        "9780141439519",  # wrong check digit
        "0141439514",  # wrong ISBN-10 check digit
        "9770141439518",  # not a 978/979 prefix
        "978014143951",  # 12 digits
        "12345",
        "ISBN9780141439518",
        "X141439513",  # an X only as the last ISBN-10 character
        "",
    ],
)
def test_not_an_isbn_is_none(raw):
    assert normalize_isbn(raw) is None


def test_an_isbn_10_is_cleaned_or_dropped():
    assert clean_isbn10("0-14-143951-3") == "0141439513"
    assert clean_isbn10("080442957x") == "080442957X"
    assert clean_isbn10("0141439514") is None
    assert clean_isbn10(141439513) is None
