#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/23 13:31:10.934244
Revised: 2026/12/23 14:25:16.208219

What an entry records of its title's popularity when it is added
(catalog/entry_snapshot.py): how many people tracked it on Renar and how many
votes it had on TMDB, for every way an entry is made.
"""

import re
import threading
from pathlib import Path

import pytest
from _catalog_helpers import FILM, catalog_title_id
from _media_helpers import _create
from _race_helpers import fail_flush_adding
from _renar_archive import archive, run_import

from renar_backend.database import SessionLocal
from renar_backend.models import LibraryEntry, MediaType, Title
from renar_backend.users import tvtime_import

_SRC = Path(__file__).parents[1] / "src" / "renar_backend"
_CREATORS = {"routers/media.py": 1, "users/renar_import_library.py": 1, "users/tvtime_import.py": 2}


def _snapshots() -> list[tuple[int | None, int | None]]:
    with SessionLocal() as db:
        entries = db.query(LibraryEntry).order_by(LibraryEntry.id)
        return [(e.renar_trackers_at_add, e.tmdb_votes_at_add) for e in entries]


def _set_votes(title_id: int, votes: int) -> None:
    with SessionLocal() as db:
        db.get(Title, title_id).tmdb_vote_count = votes
        db.commit()


def test_each_adder_counts_those_before_them(client, alice, bob):
    _create(client, alice[1], title="Heat")
    _create(client, alice[1], title="Ran")
    _create(client, bob[1], title="Heat")
    assert _snapshots() == [(0, None), (0, None), (1, None)]


def test_the_votes_are_those_tmdb_gave_and_stay_as_they_were(client, alice, fake_tmdb):
    fake_tmdb.record_film()
    title_id = catalog_title_id("film", 603, "The Matrix")
    item = client.post("/media", json={"media_type": "film", "title_id": title_id}, headers=alice[1]).json()
    assert _snapshots() == [(0, FILM["vote_count"])]
    _set_votes(title_id, 1234)
    client.patch(f"/media/{item['id']}", json={"status": "completed"}, headers=alice[1]).raise_for_status()
    assert _snapshots() == [(0, FILM["vote_count"])]


def test_the_answer_does_not_show_the_snapshot(client, alice):
    assert not {"renar_trackers_at_add", "tmdb_votes_at_add"} & set(_create(client, alice[1]))


def test_two_people_adding_at_once_get_different_counts(client, alice, bob, make_user):
    _create(client, make_user("carol")[1], title="Heat")  # the title exists, so neither add makes it
    start = threading.Barrier(2)

    def add(headers):
        start.wait()
        _create(client, headers, title="Heat")

    adders = [threading.Thread(target=add, args=(user[1],)) for user in (alice, bob)]
    for adder in adders:
        adder.start()
    for adder in adders:
        adder.join()
    assert sorted(_snapshots()[1:]) == [(1, None), (2, None)]


def test_a_failed_add_leaves_nothing(client, alice):
    with fail_flush_adding(LibraryEntry, RuntimeError("no")), pytest.raises(RuntimeError):
        client.post("/media", json={"media_type": "film", "title": "Heat"}, headers=alice[1])
    assert _snapshots() == []


def test_a_renar_import_records_it_as_of_the_import(client, alice, bob):
    _create(client, bob[1], title="Heat")
    with SessionLocal() as db:
        title_id = db.query(Title.id).filter(Title.title == "Heat").scalar()
    _set_votes(title_id, 77)
    row = {"source": "films", "ref": None, "title": "Heat", "status": "watching", "added_at": "2026-08-01T00:00:00Z"}
    run_import(alice[0]["id"], archive(library=[row]))
    assert _snapshots()[1] == (1, 77)


def test_both_tv_time_paths_record_it(client, alice, bob):
    _create(client, bob[1], title="Dark", media_type="tv_show")
    job = tvtime_import._Import.__new__(tvtime_import._Import)
    with SessionLocal() as db:
        job.db, job.user_id = db, alice[0]["id"]
        job._special_show_entry({"id": 555, "name": "Lost"}, "Lost")
        db.commit()
    req = tvtime_import._EntryRequest(
        user_id=alice[0]["id"],
        media_type=MediaType.tv_show,
        title="Dark",
        tmdb_id=None,
        title_meta={},
        entry_fields={"status": "watching"},
        title_key=("tv_show", "dark"),
        tmdb_key=None,
        existing_map={},
        reconcile=lambda _entry, _fields: False,
    )
    with SessionLocal() as db:
        tvtime_import._insert_entry(db, req)
    assert _snapshots()[1:] == [(0, None), (1, None)]


def test_no_other_code_makes_an_entry():
    """A new creator must take the snapshot, and be added here."""
    found = {}
    for path in _SRC.rglob("*.py"):
        made = len(re.findall(r"(?<!class )\bLibraryEntry\(", path.read_text(encoding="utf-8")))
        if made:
            found[path.relative_to(_SRC).as_posix()] = made
    assert found == _CREATORS
    for name in _CREATORS:
        source = (_SRC / name).read_text(encoding="utf-8")
        assert source.count("take_add_snapshot(") == _CREATORS[name]
