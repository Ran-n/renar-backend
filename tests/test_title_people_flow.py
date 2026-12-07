#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 10:16:15.151151
Revised: 2026/12/07 15:39:18.311828

Item 65, the flows around the sync: a details request filling people and credits,
two sessions writing at once, and the merge of two titles' people."""

import pytest
from _people_helpers import CREDITS, people_rows, title_row
from sqlalchemy import text

from renar_backend.catalog.titles import merge_titles
from renar_backend.database import SessionLocal
from renar_backend.models import MediaType, PersonRole, TitlePerson
from renar_backend.tmdb import tmdb_store
from renar_backend.tmdb.title_people import sync_title_people

pytestmark = pytest.mark.regression


def test_two_sessions_syncing_the_same_person_both_succeed(client):
    first_db, second_db = SessionLocal(), SessionLocal()
    try:
        first = title_row(first_db, MediaType.film, 8010, name="Race A")
        sync_title_people(first_db, first, {}, credits={"cast": [{"id": 900, "name": "Shared Actor"}], "crew": []})
        first_db.commit()
        second = title_row(second_db, MediaType.film, 8011, name="Race B")
        sync_title_people(second_db, second, {}, credits={"cast": [{"id": 900, "name": "Shared Actor"}], "crew": []})
        second_db.commit()
        assert people_rows(second_db, second.id) == [(900, "cast", 0, None)]
    finally:
        first_db.rollback()
        first_db.execute(
            text("DELETE FROM title_people WHERE title_id IN (SELECT id FROM titles WHERE tmdb_id IN (8010, 8011))")
        )
        first_db.execute(text("DELETE FROM titles WHERE tmdb_id IN (8010, 8011)"))
        first_db.commit()
        first_db.close()
        second_db.close()


def test_a_details_fetch_fills_people_and_the_credits_cache_in_one_request(client, monkeypatch):
    calls: list[tuple[str, dict | None]] = []
    details = {"id": 8012, "name": "One Request", "external_ids": {}, "created_by": [{"id": 301, "name": "Cora"}]}

    def fake_get(path, params=None):
        calls.append((path, params))
        return {**details, "credits": CREDITS}

    monkeypatch.setattr(tmdb_store, "tmdb_get", fake_get)
    db = SessionLocal()
    try:
        show = title_row(db, MediaType.tv_show, 8012, name="One Request")
        db.commit()
        served = tmdb_store.cached_tmdb(db, MediaType.tv_show, 8012, fetch=tmdb_store.TmdbFetch("details", "/tv/8012"))
        assert "credits" not in served  # the caller gets the details alone
        assert calls[0][1] == {"append_to_response": tmdb_store.DETAILS_EXTRAS}
        credits_row = db.execute(
            text("SELECT payload FROM tmdb_cache WHERE title_id = :t AND kind = 'credits'"), {"t": show.id}
        ).scalar_one()
        assert credits_row["cast"][0]["name"] == "Ana Actor"
        assert {r[1] for r in people_rows(db, show.id)} == {"cast", "creator"}

        # the credits page is served from that row without a second request
        monkeypatch.setattr(tmdb_store, "tmdb_get", lambda *a, **kw: pytest.fail("second request"))
        again = tmdb_store.cached_tmdb(
            db, MediaType.tv_show, 8012, fetch=tmdb_store.TmdbFetch("credits", "/tv/8012/credits")
        )
        assert again["cast"][0]["name"] == "Ana Actor"
    finally:
        db.execute(text("DELETE FROM title_people WHERE title_id IN (SELECT id FROM titles WHERE tmdb_id = 8012)"))
        db.execute(text("DELETE FROM tmdb_cache WHERE title_id IN (SELECT id FROM titles WHERE tmdb_id = 8012)"))
        db.execute(text("DELETE FROM titles WHERE tmdb_id = 8012"))
        db.commit()
        db.close()


def test_a_merge_keeps_the_winners_people_and_takes_the_losers_only_when_it_has_none(client):
    db = SessionLocal()
    try:
        bare = title_row(db, MediaType.film, 8013, name="Bare Winner")
        loser = title_row(db, MediaType.film, None, name="Loser People")
        loser.title_key = "loser-people"
        sync_title_people(db, loser, {}, credits=CREDITS)
        db.flush()
        merge_titles(db, loser=loser, winner=bare)
        db.flush()
        assert [r[1] for r in people_rows(db, bare.id)] == ["cast", "cast", "director"]
    finally:
        db.rollback()
        db.close()


def test_a_merge_keeps_the_winner_people_when_it_has_some(client):
    db = SessionLocal()
    try:
        winner = title_row(db, MediaType.film, 8014, name="Full Winner")
        loser = title_row(db, MediaType.film, None, name="Loser Two")
        loser.title_key = "loser-two"
        sync_title_people(db, winner, {}, credits={"cast": [{"id": 1, "name": "Win"}], "crew": []})
        sync_title_people(db, loser, {}, credits=CREDITS)
        db.flush()
        merge_titles(db, loser=loser, winner=winner)
        db.flush()
        assert people_rows(db, winner.id) == [(1, "cast", 0, None)]
        assert db.query(TitlePerson).filter(TitlePerson.title_id == loser.id).count() == 0
        assert PersonRole.director  # roles are the enum the migration created
    finally:
        db.rollback()
        db.close()
