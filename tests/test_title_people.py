#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 10:16:15.043785
Revised: 2026/12/07 15:39:18.250163

Item 65: a title's main cast, directors and creators, from one details request
(append_to_response credits) whose credits are cached as their own row."""

import pytest
from _people_helpers import CREDITS, people_rows, title_row

from renar_backend.database import SessionLocal
from renar_backend.models import MediaType, Person
from renar_backend.tmdb.title_people import CAST_LIMIT, sync_title_people

pytestmark = pytest.mark.regression


def test_a_film_stores_cast_in_order_with_characters_and_its_directors(client):
    db = SessionLocal()
    try:
        film = title_row(db, MediaType.film, 8001, name="People Film")
        sync_title_people(db, film, {}, credits=CREDITS)
        db.flush()
        assert people_rows(db, film.id) == [
            (101, "cast", 0, "Lead"),
            (102, "cast", 1, "Friend"),
            (201, "director", 0, None),
        ]  # the editor is crew, not stored
    finally:
        db.rollback()
        db.close()


def test_a_show_stores_creators_from_the_details_and_no_directors(client):
    db = SessionLocal()
    try:
        show = title_row(db, MediaType.tv_show, 8002, name="People Show")
        details = {"created_by": [{"id": 301, "name": "Cora Creator"}]}
        sync_title_people(db, show, details, credits={**CREDITS, "crew": CREDITS["crew"]})
        db.flush()
        assert people_rows(db, show.id) == [
            (101, "cast", 0, "Lead"),
            (102, "cast", 1, "Friend"),
            (301, "creator", 0, None),
        ]
    finally:
        db.rollback()
        db.close()


def test_only_the_first_twenty_cast_members_are_stored(client):
    db = SessionLocal()
    try:
        film = title_row(db, MediaType.film, 8003, name="Big Cast")
        cast = [{"id": 1000 + n, "name": f"Actor {n}", "character": f"Role {n}"} for n in range(CAST_LIMIT + 5)]
        sync_title_people(db, film, {}, credits={"cast": cast, "crew": []})
        db.flush()
        stored = [row for row in people_rows(db, film.id) if row[1] == "cast"]
        assert len(stored) == CAST_LIMIT
        assert stored[-1][0] == 1000 + CAST_LIMIT - 1
    finally:
        db.rollback()
        db.close()


def test_a_duplicate_in_one_role_is_stored_once(client):
    db = SessionLocal()
    try:
        film = title_row(db, MediaType.film, 8004, name="Duplicate Cast")
        cast = [{"id": 5, "name": "Twice", "character": "One"}, {"id": 5, "name": "Twice", "character": "Two"}]
        sync_title_people(db, film, {}, credits={"cast": cast, "crew": []})
        db.flush()
        assert people_rows(db, film.id) == [(5, "cast", 0, "One")]
    finally:
        db.rollback()
        db.close()


def test_one_person_in_two_roles_has_two_rows(client):
    db = SessionLocal()
    try:
        film = title_row(db, MediaType.film, 8005, name="Both Roles")
        credits = {
            "cast": [{"id": 7, "name": "Multi", "character": "Himself"}],
            "crew": [{"id": 7, "name": "Multi", "job": "Director"}],
        }
        sync_title_people(db, film, {}, credits=credits)
        db.flush()
        assert people_rows(db, film.id) == [(7, "cast", 0, "Himself"), (7, "director", 0, None)]
        person = db.query(Person).filter(Person.tmdb_id == 7).one()
        assert person is not None
    finally:
        db.rollback()
        db.close()


def test_a_renamed_person_follows_tmdb_and_a_non_empty_role_replaces_the_stored_one(client):
    db = SessionLocal()
    try:
        film = title_row(db, MediaType.film, 8006, name="Replace People")
        sync_title_people(db, film, {}, credits=CREDITS)
        db.flush()
        renamed = {"cast": [{"id": 101, "name": "Ana Renamed", "character": "Hero"}], "crew": []}
        sync_title_people(db, film, {}, credits=renamed)
        db.flush()
        assert db.query(Person).filter(Person.tmdb_id == 101).one().name == "Ana Renamed"
        assert people_rows(db, film.id) == [(101, "cast", 0, "Hero"), (201, "director", 0, None)]  # director kept
    finally:
        db.rollback()
        db.close()


def test_an_empty_or_missing_list_leaves_the_stored_people(client):
    db = SessionLocal()
    try:
        film = title_row(db, MediaType.film, 8007, name="Keep People")
        sync_title_people(db, film, {}, credits=CREDITS)
        db.flush()
        before = people_rows(db, film.id)
        sync_title_people(db, film, {}, credits={"cast": [], "crew": None})
        db.flush()
        assert people_rows(db, film.id) == before
    finally:
        db.rollback()
        db.close()


def test_a_missing_credits_payload_keeps_the_cast_and_directors(client):
    db = SessionLocal()
    try:
        film = title_row(db, MediaType.film, 8008, name="No Credits")
        sync_title_people(db, film, {}, credits=CREDITS)
        db.flush()
        before = people_rows(db, film.id)
        sync_title_people(db, film, {}, credits=None)
        db.flush()
        assert people_rows(db, film.id) == before
    finally:
        db.rollback()
        db.close()


def test_malformed_entries_are_skipped_and_never_raise(client, caplog):
    db = SessionLocal()
    try:
        film = title_row(db, MediaType.film, 8009, name="Messy People")
        credits = {
            "cast": [
                "junk",
                {"id": True, "name": "Bool"},
                {"id": 9},
                {"id": 10, "name": "   "},
                {"id": 11, "name": "Ok"},
            ],
            "crew": [None, {"id": 12, "name": "Dir", "job": "Director"}, {"job": "Director"}],
        }
        with caplog.at_level("DEBUG", logger="renar_backend.tmdb.title_people"):
            sync_title_people(db, film, {"created_by": "not a list"}, credits=credits)
        db.flush()
        assert people_rows(db, film.id) == [(11, "cast", 0, None), (12, "director", 0, None)]
        assert "skipping malformed cast entry" in caplog.text
    finally:
        db.rollback()
        db.close()
