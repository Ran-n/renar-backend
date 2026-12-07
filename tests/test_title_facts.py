#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 09:47:23.827361
Revised: 2026/12/07 15:39:18.186557

Item 64: countries, original language, studios and networks of each title,
read from the TMDB details payload without any extra request."""

import pytest
from sqlalchemy import text

from renar_backend.catalog.titles import merge_titles
from renar_backend.database import SessionLocal
from renar_backend.models import Company, MediaType, Network, Title
from renar_backend.tmdb import tmdb_store

pytestmark = pytest.mark.regression

FILM_DETAILS = {
    "original_language": "fr",
    "production_countries": [{"iso_3166_1": "FR", "name": "France"}, {"iso_3166_1": "us", "name": "USA"}],
    "production_companies": [{"id": 1, "name": "Studio One"}, {"id": 2, "name": "Studio Two"}],
}
SHOW_DETAILS = {
    "original_language": "en",
    "origin_country": ["GB", "us"],
    "production_countries": [{"iso_3166_1": "IE", "name": "Ireland"}],
    "production_companies": [{"id": 3, "name": "Make Co"}],
    "networks": [{"id": 10, "name": "Channel Ten"}],
}


def _title(db, media_type: MediaType, tmdb_id: int | None, *, name: str) -> Title:
    title = Title(media_type=media_type, tmdb_id=tmdb_id, title=name, title_key=None)
    db.add(title)
    db.flush()
    return title


def _countries(db, title_id: int) -> list[str]:
    rows = db.execute(text("SELECT country_code FROM title_countries WHERE title_id = :t ORDER BY 1"), {"t": title_id})
    return [row[0] for row in rows]


def _links(db, table: str, column: str, *, title_id: int) -> list[int]:
    rows = db.execute(text(f"SELECT {column} FROM {table} WHERE title_id = :t ORDER BY 1"), {"t": title_id})
    return [row[0] for row in rows]


def test_a_film_stores_language_countries_and_companies(client):
    db = SessionLocal()
    try:
        film = _title(db, MediaType.film, 9001, name="Facts Film")
        tmdb_store.sync_title_details(db, film, FILM_DETAILS)
        db.flush()

        assert film.original_language == "fr"
        assert _countries(db, film.id) == ["FR", "US"]  # films use production_countries, codes upper-cased
        companies = db.query(Company).filter(Company.tmdb_id.in_([1, 2])).order_by(Company.tmdb_id).all()
        assert [c.name for c in companies] == ["Studio One", "Studio Two"]
        assert _links(db, "title_companies", "company_id", title_id=film.id) == sorted(c.id for c in companies)
        assert _links(db, "title_networks", "network_id", title_id=film.id) == []
    finally:
        db.rollback()
        db.close()


def test_a_show_uses_origin_country_and_stores_networks(client):
    db = SessionLocal()
    try:
        show = _title(db, MediaType.tv_show, 9002, name="Facts Show")
        tmdb_store.sync_title_details(db, show, SHOW_DETAILS)
        db.flush()

        assert show.original_language == "en"
        assert _countries(db, show.id) == ["GB", "US"]  # origin_country, not production_countries
        network = db.query(Network).filter(Network.tmdb_id == 10).one()
        assert _links(db, "title_networks", "network_id", title_id=show.id) == [network.id]
    finally:
        db.rollback()
        db.close()


def test_an_empty_or_missing_list_leaves_the_stored_links(client):
    db = SessionLocal()
    try:
        show = _title(db, MediaType.tv_show, 9003, name="Keep Show")
        tmdb_store.sync_title_details(db, show, SHOW_DETAILS)
        db.flush()
        tmdb_store.sync_title_details(
            db, show, {"origin_country": [], "production_companies": None, "networks": "not a list"}
        )
        db.flush()
        assert _countries(db, show.id) == ["GB", "US"]
        assert len(_links(db, "title_companies", "company_id", title_id=show.id)) == 1
        assert len(_links(db, "title_networks", "network_id", title_id=show.id)) == 1
    finally:
        db.rollback()
        db.close()


def test_a_non_empty_list_replaces_the_stored_one(client):
    db = SessionLocal()
    try:
        show = _title(db, MediaType.tv_show, 9004, name="Replace Show")
        tmdb_store.sync_title_details(db, show, SHOW_DETAILS)
        db.flush()
        tmdb_store.sync_title_details(db, show, {"origin_country": ["AU"], "production_companies": []})
        db.flush()
        assert _countries(db, show.id) == ["AU"]
        assert len(_links(db, "title_companies", "company_id", title_id=show.id)) == 1  # empty list: kept
    finally:
        db.rollback()
        db.close()


def test_a_renamed_company_follows_tmdb_and_is_shared_by_titles(client):
    db = SessionLocal()
    try:
        first = _title(db, MediaType.film, 9005, name="First")
        second = _title(db, MediaType.film, 9006, name="Second")
        tmdb_store.sync_title_details(db, first, {"production_companies": [{"id": 77, "name": "Old Name"}]})
        tmdb_store.sync_title_details(db, second, {"production_companies": [{"id": 77, "name": "New Name"}]})
        db.flush()
        company = db.query(Company).filter(Company.tmdb_id == 77).one()
        assert company.name == "New Name"
        assert _links(db, "title_companies", "company_id", title_id=first.id) == [company.id]
        assert _links(db, "title_companies", "company_id", title_id=second.id) == [company.id]
    finally:
        db.rollback()
        db.close()


def test_malformed_entries_are_skipped_and_never_raise(client, caplog):
    db = SessionLocal()
    try:
        film = _title(db, MediaType.film, 9007, name="Messy")
        payload = {
            "original_language": 12,
            "production_countries": [None, {"iso_3166_1": "USA"}, {"iso_3166_1": 5}, {"iso_3166_1": "de"}],
            "production_companies": [
                "string",
                {"id": True, "name": "bool id"},
                {"id": -4, "name": "negative"},
                {"id": 8},
                {"id": 8, "name": "Good"},
                {"id": 8, "name": "Duplicate"},
            ],
        }
        with caplog.at_level("DEBUG", logger="renar_backend.tmdb.title_facts"):
            tmdb_store.sync_title_details(db, film, payload)
        db.flush()
        assert film.original_language is None
        assert _countries(db, film.id) == ["DE"]
        assert [c.name for c in db.query(Company).filter(Company.tmdb_id == 8)] == ["Good"]
        assert "skipping malformed production company entry" in caplog.text
    finally:
        db.rollback()
        db.close()


def test_the_details_sync_makes_no_extra_request(client, monkeypatch):
    def refuse(*args, **kwargs):
        raise AssertionError("the facts sync must not call TMDB")

    monkeypatch.setattr(tmdb_store, "tmdb_get", refuse)
    db = SessionLocal()
    try:
        show = _title(db, MediaType.tv_show, 9008, name="Offline")
        tmdb_store.sync_title_details(db, show, SHOW_DETAILS)
        db.flush()
        assert show.original_language == "en"
    finally:
        db.rollback()
        db.close()


def test_a_merge_moves_the_loser_links_the_winner_lacks(client):
    db = SessionLocal()
    try:
        winner = _title(db, MediaType.film, 9009, name="Winner Facts")
        loser = _title(db, MediaType.film, None, name="Loser Facts")
        loser.title_key = "loser-facts"
        tmdb_store.sync_title_details(db, winner, {"production_countries": [{"iso_3166_1": "FR"}]})
        tmdb_store.sync_title_details(
            db,
            loser,
            {
                "original_language": "de",
                "production_countries": [{"iso_3166_1": "FR"}, {"iso_3166_1": "DE"}],
                "production_companies": [{"id": 55, "name": "Loser Co"}],
            },
        )
        db.flush()

        merge_titles(db, loser=loser, winner=winner)
        db.flush()

        assert _countries(db, winner.id) == ["DE", "FR"]
        assert len(_links(db, "title_companies", "company_id", title_id=winner.id)) == 1
        assert winner.original_language == "de"
        assert db.query(Title).filter(Title.id == loser.id).count() == 0
    finally:
        db.rollback()
        db.close()


def test_two_sessions_syncing_the_same_company_both_succeed(client):
    """Two syncs of titles sharing a company, each committed from its own session: the second
    upserts the row the first created instead of failing on the unique tmdb id."""
    first_db, second_db = SessionLocal(), SessionLocal()
    try:
        first = _title(first_db, MediaType.film, 9010, name="Race One")
        tmdb_store.sync_title_details(first_db, first, {"production_companies": [{"id": 90, "name": "Shared"}]})
        first_db.commit()
        second = _title(second_db, MediaType.film, 9011, name="Race Two")
        tmdb_store.sync_title_details(second_db, second, {"production_companies": [{"id": 90, "name": "Shared"}]})
        second_db.commit()
        company = second_db.query(Company).filter(Company.tmdb_id == 90).one()
        assert _links(second_db, "title_companies", "company_id", title_id=second.id) == [company.id]
    finally:
        first_db.rollback()
        first_db.execute(
            text("DELETE FROM title_companies WHERE title_id IN (SELECT id FROM titles WHERE tmdb_id IN (9010, 9011))")
        )
        first_db.query(Title).filter(Title.tmdb_id.in_([9010, 9011])).delete(synchronize_session=False)
        first_db.commit()
        first_db.close()
        second_db.close()
