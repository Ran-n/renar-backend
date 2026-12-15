#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 22:59:18.398432
Revised: 2026/12/14 22:59:18.635017

Regression tests for find_or_create_title's insert race: a title another request
inserted first is locked for the caller's transaction, as a title found directly
is, so the title cleanup cannot delete it before the caller's own write; and a
title the cleanup removed again before it was found is inserted once more.
"""

import pytest
from sqlalchemy.exc import IntegrityError

from renar_backend.catalog import titles
from renar_backend.catalog.titles import TitleSpec, find_or_create_title
from renar_backend.database import SessionLocal
from renar_backend.models import MediaType

pytestmark = pytest.mark.regression


class _Duplicate(Exception):
    def __init__(self):
        super().__init__("duplicate key")
        self.sqlstate = "23505"


def _first_call_misses(real):
    """find_title that misses on its first call, as it does before a concurrent insert lands."""
    calls = []

    def find(db, spec):
        calls.append(spec)
        return None if len(calls) == 1 else real(db, spec)

    return find


def test_a_title_another_request_inserted_first_is_locked_for_the_caller(monkeypatch):
    spec = TitleSpec(MediaType.film, tmdb_id=424242, title="Race film")
    with SessionLocal() as db:
        other = find_or_create_title(db, spec)  # the other request's committed title
        other_id = other.id
        db.commit()
        monkeypatch.setattr(titles, "find_title", _first_call_misses(titles.find_title))
        monkeypatch.setattr(titles, "_insert_title", _raise_duplicate_once(titles._insert_title))
        locked = []
        real_lock = titles.lock_for_reference

        def spy(db, title):
            result = real_lock(db, title)
            if title is not None:
                locked.append(title.id)
            return result

        monkeypatch.setattr(titles, "lock_for_reference", spy)
        found = find_or_create_title(db, spec)
        assert found.id == other_id
        assert locked == [other_id]


def test_a_title_the_cleanup_removed_before_it_was_found_is_inserted_once_more(monkeypatch):
    spec = TitleSpec(MediaType.film, tmdb_id=434343, title="Vanished film")
    with SessionLocal() as db:
        monkeypatch.setattr(titles, "_insert_title", _raise_duplicate_once(titles._insert_title))
        created = find_or_create_title(db, spec)
        assert created.id is not None and created.title == "Vanished film"
        db.commit()


def _raise_duplicate_once(real):
    calls = []

    def insert(db, spec):
        calls.append(spec)
        if len(calls) == 1:
            raise IntegrityError("INSERT", {}, _Duplicate())
        return real(db, spec)

    return insert
