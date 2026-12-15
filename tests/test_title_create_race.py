#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 04:45:28.324404
Revised: 2026/12/14 04:45:28.324404

A title created by another request between a lookup and an insert
(catalog/titles.py find_or_create_title) is found and used, and the recovery is
logged at INFO, not silently taken.
"""

import logging

import pytest
from _catalog_helpers import seed_title

from renar_backend.catalog import titles
from renar_backend.catalog.titles import TitleSpec, find_or_create_title
from renar_backend.database import SessionLocal
from renar_backend.models import MediaType

pytestmark = pytest.mark.regression


def test_a_title_created_meanwhile_is_used_and_the_recovery_logged(monkeypatch, caplog):
    with SessionLocal() as db:
        seed_title(db, MediaType.film, tmdb_id=701, title="Raced")
    real_find = titles.find_title
    lookups: list[int] = []

    def first_lookup_misses(db, spec):
        lookups.append(1)
        return None if len(lookups) == 1 else real_find(db, spec)

    monkeypatch.setattr(titles, "find_title", first_lookup_misses)
    spec = TitleSpec(MediaType.film, tmdb_id=701, title="Raced")
    with SessionLocal() as db, caplog.at_level(logging.INFO, logger="renar_backend.catalog.titles"):
        title = find_or_create_title(db, spec)
    assert title.tmdb_id == 701
    assert "created by another request meanwhile" in caplog.text
