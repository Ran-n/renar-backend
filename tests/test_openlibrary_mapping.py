#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 05:43:17.518079
Revised: 2026/12/13 21:44:12.743020

Open Library JSON to Renar's shapes (openlibrary/mapping.py, item 73): pure
cases with no network: no authors, no cover, no page count, odd values.
"""

import pytest

from renar_backend.openlibrary import mapping


def test_a_doc_without_authors_cover_or_pages_still_maps():
    out = mapping.candidate({"key": "/works/OL1W", "title": "  Bare  "})
    assert out == {
        "media_type": "book",
        "openlibrary_work_id": "OL1W",
        "title": "Bare",
        "year": None,
        "authors": [],
        "page_count": None,
        "poster_url": None,
    }


@pytest.mark.parametrize(
    "doc",
    [
        {"title": "No key"},
        {"key": "/works/OL1W"},
        {"key": "/works/OL1W", "title": "  "},
        {"key": "/books/OL1M", "title": "t"},
    ],
)
def test_a_doc_without_a_work_id_or_title_is_skipped(doc):
    assert mapping.candidate(doc) is None
    assert mapping.candidates([doc, "junk"]) == []


@pytest.mark.parametrize(
    ("cover", "expected"),
    [(14348537, "/images/covers/14348537?size=w342"), (-1, None), (0, None), (True, None), ("5", None), (2**31, None)],
)
def test_cover_urls(cover, expected):
    assert mapping.cover_url(cover) == expected


def test_authors_keep_their_order_and_drop_bad_ids_and_names():
    doc = {
        "key": "/works/OL2W",
        "title": "Two",
        "author_name": ["Ana", "", "Bea", "Cai"],
        "author_key": ["OL1A", "OL2A", "bad", None],
    }
    assert mapping.candidate(doc)["authors"] == [
        {"openlibrary_author_id": "OL1A", "name": "Ana"},
        {"openlibrary_author_id": None, "name": "Bea"},
        {"openlibrary_author_id": None, "name": "Cai"},
    ]


@pytest.mark.parametrize(("pages", "expected"), [(351, 351), (0, None), (-3, None), (10**6, None), ("351", None)])
def test_page_counts_outside_the_bounds_are_unknown(pages, expected):
    assert mapping.candidate({"key": "/works/OL3W", "title": "P", "number_of_pages_median": pages})["page_count"] == (
        expected
    )


@pytest.mark.parametrize(("year", "expected"), [(1813, 1813), (-700, -700), (9999, None), (True, None)])
def test_years(year, expected):
    assert mapping.candidate({"key": "/works/OL4W", "title": "Y", "first_publish_year": year})["year"] == expected


@pytest.mark.parametrize(
    ("work", "expected"),
    [
        ({"description": "Plain"}, "Plain"),
        ({"description": {"value": " Typed "}}, "Typed"),
        ({}, None),
        ({"description": 3}, None),
    ],
)
def test_description_shapes(work, expected):
    assert mapping.description(work) == expected


def test_genres_are_the_first_twenty_subjects():
    subjects = [f"S{i}" for i in range(30)] + [5, " "]
    assert mapping.genres({"subjects": subjects}) == [f"S{i}" for i in range(20)]
    assert mapping.genres({"subjects": "x"}) == []


def test_work_ids():
    assert mapping.work_id_of("/works/OL45883W") == "OL45883W"
    assert mapping.work_id_of("OL45883W") == "OL45883W"
    assert mapping.work_id_of("/works/OL1M") is None
    assert mapping.work_id_of(None) is None


def test_a_language_entry_without_a_string_key_is_no_language():
    record = {"languages": [{"key": None}, "eng", {"key": "/languages/spa"}]}
    assert mapping._language(record) == "spa"
