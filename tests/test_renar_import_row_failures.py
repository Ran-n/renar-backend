#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 22:59:18.180598
Revised: 2026/12/23 13:26:09.570412

Regression tests for a Renar library import's failed rows: a row the database
refuses on a constraint is rolled back, counted and left out while the run goes
on (the log names the constraint, never the refused values); a new entry for a
still-airing show marked completed is corrected like an existing one; a book
whose work is gone and whose title is blank is skipped; and a rolled-back insert
leaves its title unmarked as refreshed.
"""

import logging
from collections import Counter
from types import SimpleNamespace

import pytest
from sqlalchemy.exc import IntegrityError
from test_renar_import import _import_into, _library_7z
from test_renar_import_books import _entries, _row, library  # noqa: F401 the Open Library fake

from renar_backend.catalog.titles import TitleSpec, find_or_create_title
from renar_backend.database import SessionLocal
from renar_backend.models import LibraryEntry, MediaType, Title, WatchStatus
from renar_backend.users.renar_import_library import _LibraryImport, _LibraryRow
from renar_backend.users.renar_import_run import ImportRun

pytestmark = pytest.mark.regression

_COUNTERS = ("library_entries", "library_skipped", "library_updated", "episodes")


class _Refused(Exception):
    """A database error as psycopg raises it: a SQLSTATE, a constraint name and a DETAIL
    line that repeats the refused value, which must never reach a log."""

    def __init__(self, constraint: str):
        super().__init__(f"DETAIL: Key (email)=(secret@example.invalid) violates {constraint}")
        self.sqlstate = "23503"
        self.diag = SimpleNamespace(constraint_name=constraint)


def _run(user_id: int) -> ImportRun:
    summary = dict.fromkeys(_COUNTERS, 0)
    return ImportRun(user_id=user_id, summary=summary, report=lambda **fields: None, rewatches_left=0)


def _film(db, name: str) -> Title:
    title = find_or_create_title(db, TitleSpec(MediaType.film, title=name))
    db.commit()
    return title


def _film_row(name: str) -> dict:
    return {"source": "films", "title": name, "status": "watching"}


def _refuse_once(db, monkeypatch) -> None:
    """Makes the next flush the import makes refuse a row on a foreign key, then flushes normally."""
    real_flush = db.flush
    refusals = []

    def flush(*args, **kwargs):
        if not refusals:
            refusals.append(True)
            raise IntegrityError("INSERT", {}, _Refused("fk_library_entry_title"))
        return real_flush(*args, **kwargs)

    monkeypatch.setattr(db, "flush", flush)


def test_a_row_the_database_refuses_is_rolled_back_counted_and_the_run_goes_on(alice, monkeypatch, caplog):
    user, _ = alice
    with SessionLocal() as db:
        _film(db, "Refused film")
        _film(db, "Kept film")
        run = _run(user["id"])
        job = _LibraryImport(db, run)
        _refuse_once(db, monkeypatch)
        with caplog.at_level(logging.WARNING):
            job.import_all([_film_row("Refused film"), _film_row("Kept film")])
    assert run.summary["library_skipped"] == 1
    assert run.summary["library_entries"] == 1
    assert job.dropped == Counter({"rows the database refused on a constraint": 1})
    assert "sqlstate 23503, constraint fk_library_entry_title" in caplog.text
    assert "secret" not in caplog.text
    with SessionLocal() as db:
        kept = db.query(LibraryEntry).filter(LibraryEntry.user_id == user["id"]).all()
        assert [entry.title_ref.title for entry in kept] == ["Kept film"]


def test_a_refused_insert_leaves_its_title_unmarked_as_refreshed(alice, monkeypatch):
    user, _ = alice
    with SessionLocal() as db:
        title = _film(db, "Unmarked film")
        title_id = title.id
        run = _run(user["id"])
        run.refreshed_titles.add(title_id)  # what screen_title does before its refresh writes
        job = _LibraryImport(db, run)
        _refuse_once(db, monkeypatch)
        item = _LibraryRow(
            _film_row("Unmarked film"), MediaType.film, WatchStatus.watching, "Unmarked film", None, None, None, None
        )
        assert job._add_entry(item, title) == (None, False)
    assert title_id not in run.refreshed_titles


def _airing_show(name: str) -> None:
    with SessionLocal() as db:
        title = find_or_create_title(db, TitleSpec(MediaType.tv_show, title=name))
        title.show_status = "Returning Series"
        db.commit()


def test_a_new_entry_for_an_airing_show_marked_completed_is_corrected_to_watching(client, alice):
    user, headers = alice
    _airing_show("Airing show")
    row = {"source": "series", "title": "Airing show", "status": "completed"}
    summary = _import_into(client, _library_7z([row]), headers)
    assert summary["library_entries"] == 1
    (entry,) = _entries(user["id"])
    assert entry.status == WatchStatus.watching


def test_blank_titled_books_whose_work_is_gone_are_skipped_and_do_not_stop_the_run(client, alice, library):  # noqa: F811 the Open Library fake
    user, headers = alice
    rows = [_row(openlibrary_work_id="OL5W", title=""), _row(openlibrary_work_id="OL6W", title=""), _row()]
    summary = _import_into(client, _library_7z(rows), headers)
    assert (summary["library_entries"], summary["library_skipped"]) == (1, 2)
    with SessionLocal() as db:
        assert db.query(Title).filter(Title.title == "").count() == 0
    assert [e.title_ref.title for e in _entries(user["id"])] == ["Pride and Prejudice"]
