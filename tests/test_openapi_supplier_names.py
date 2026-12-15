#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 03:35:38.954281
Revised: 2026/12/14 18:06:26.768719

The text FastAPI publishes (every summary and description of the OpenAPI
document: routes, parameters, responses, schemas and their fields) names no
supplier: the app's own words, so a supplier can change without the published
API changing. Developer comments may still name one. TitleOut, the unused
schema, is gone from the published API.
"""

import re

import pytest

from renar_backend.main import app

pytestmark = pytest.mark.regression

SUPPLIER = re.compile(r"tmdb|open ?library|thetvdb|tvdb|wikidata", re.IGNORECASE)
PUBLISHED_KEYS = ("summary", "description")


def _published(node: object, where: str, found: list[tuple[str, str]]) -> None:
    """Collect (where, text) for every published summary and description under ``node``."""
    if isinstance(node, dict):
        for key, value in node.items():
            if key in PUBLISHED_KEYS and isinstance(value, str):
                found.append((where, value))
            else:
                _published(value, where, found)
    elif isinstance(node, list):
        for item in node:
            _published(item, where, found)


@pytest.fixture(scope="module")
def spec() -> dict:
    return app.openapi()


def test_the_document_publishes_a_real_number_of_texts(spec):
    found: list[tuple[str, str]] = []
    _published(spec, "", found)
    assert len(found) > 100, "the document's texts were not walked"


def test_no_published_text_names_a_supplier(spec):
    found: list[tuple[str, str]] = []
    for path, operations in spec["paths"].items():
        _published(operations, path, found)
    _published(spec["components"], "components", found)
    offenders = [f"{where}: {text}" for where, text in found if SUPPLIER.search(text)]
    assert not offenders, "\n".join(offenders)


def test_the_unused_title_schema_is_not_published(spec):
    assert "TitleOut" not in spec["components"]["schemas"]
