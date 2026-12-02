#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 10:05:00.000000
Revised: 2026/12/01 10:28:45.536126

Migration e57cc2892872 (item 64): the cached TMDB details pages fill each
title's original language, countries, companies and networks; malformed
entries and pages without the lists contribute nothing; downgrade removes the
tables and the column, and upgrade again refills them from the same cache.
Runs the real alembic history in child processes against a throwaway schema.
"""

import os
import subprocess
import sys
import uuid
from datetime import UTC, datetime
from pathlib import Path

import pytest
from conftest import _PG_BASE_URL
from sqlalchemy import create_engine, insert, text

from renar_backend.database import Base

pytestmark = pytest.mark.regression

_ROOT = Path(__file__).resolve().parent.parent
_BEFORE = "3507271b0c83"
_AFTER = "e57cc2892872"

FILM_PAGE = {
    "original_language": "fr",
    "production_countries": [{"iso_3166_1": "FR", "name": "France"}, {"iso_3166_1": "us"}, {"iso_3166_1": "USA"}],
    "production_companies": [{"id": 1, "name": "Studio One"}, "junk", {"id": 2, "name": "Studio Two"}],
}
SHOW_PAGE = {
    "original_language": "en",
    "origin_country": ["GB", 7, "us"],
    "production_countries": [{"iso_3166_1": "IE"}],
    "production_companies": [{"id": 1, "name": "Studio One"}],
    "networks": [{"id": 10, "name": "Channel Ten"}],
}


def _schema_url(schema: str) -> str:
    return f"{_PG_BASE_URL}?options=-csearch_path%3D{schema}"


def _alembic(schema: str, *args: str) -> None:
    result = subprocess.run(  # noqa: S603 (fixed argv, no shell)
        [sys.executable, "-m", "alembic", *args],
        cwd=_ROOT,
        env={**os.environ, "DATABASE_URL": _schema_url(schema)},
        capture_output=True,
        text=True,
        timeout=600,
        check=False,
    )
    assert result.returncode == 0, f"alembic {' '.join(args)} failed:\n{result.stderr[-4000:]}"


def _facts(engine) -> dict:
    with engine.connect() as conn:
        titles = conn.execute(text("SELECT id, original_language FROM titles ORDER BY id")).all()
        countries = conn.execute(text("SELECT title_id, country_code FROM title_countries ORDER BY 1, 2")).all()
        companies = conn.execute(
            text(
                "SELECT tl.title_id, c.tmdb_id, c.name "
                "FROM title_companies tl JOIN companies c ON c.id = tl.company_id ORDER BY 1, 2"
            )
        ).all()
        networks = conn.execute(
            text(
                "SELECT tl.title_id, n.tmdb_id, n.name "
                "FROM title_networks tl JOIN networks n ON n.id = tl.network_id ORDER BY 1, 2"
            )
        ).all()
    return {
        "languages": {row[0]: row[1] for row in titles},
        "countries": [tuple(row) for row in countries],
        "companies": [tuple(row) for row in companies],
        "networks": [tuple(row) for row in networks],
    }


def test_cached_details_fill_language_countries_companies_and_networks_and_round_trip():
    schema = f"renar_mig_{uuid.uuid4().hex[:8]}"
    admin = create_engine(_PG_BASE_URL)
    with admin.begin() as conn:
        conn.execute(text(f'CREATE SCHEMA "{schema}"'))
    try:
        _alembic(schema, "upgrade", _BEFORE)
        engine = create_engine(_schema_url(schema))
        meta = Base.metadata
        with engine.begin() as conn:
            film_id = conn.execute(
                insert(meta.tables["titles"]).values(media_type="film", title="Film", title_key="film")
            ).inserted_primary_key[0]
            show_id = conn.execute(
                insert(meta.tables["titles"]).values(media_type="tv_show", title="Show", title_key="show")
            ).inserted_primary_key[0]
            bare_id = conn.execute(
                insert(meta.tables["titles"]).values(media_type="film", title="Bare", title_key="bare")
            ).inserted_primary_key[0]
            for title_id, payload in (
                (film_id, FILM_PAGE),
                (show_id, SHOW_PAGE),
                (bare_id, {"title": "no lists here"}),
            ):
                conn.execute(
                    insert(meta.tables["tmdb_cache"]).values(
                        title_id=title_id,
                        kind="details",
                        season=-1,
                        language="en",
                        payload=payload,
                        fetched_at=datetime.now(UTC),
                    )
                )
        _alembic(schema, "upgrade", _AFTER)
        facts = _facts(engine)
        assert facts["languages"] == {film_id: "fr", show_id: "en", bare_id: None}
        assert facts["countries"] == [(film_id, "FR"), (film_id, "US"), (show_id, "GB"), (show_id, "US")]
        assert facts["companies"] == [
            (film_id, 1, "Studio One"),
            (film_id, 2, "Studio Two"),
            (show_id, 1, "Studio One"),
        ]
        assert facts["networks"] == [(show_id, 10, "Channel Ten")]
        engine.dispose()

        _alembic(schema, "downgrade", _BEFORE)
        engine = create_engine(_schema_url(schema))
        with engine.connect() as conn:
            columns = (
                conn.execute(
                    text(
                        "SELECT column_name FROM information_schema.columns "
                        "WHERE table_schema = :schema AND table_name = 'titles'"
                    ),
                    {"schema": schema},
                )
                .scalars()
                .all()
            )
            tables = (
                conn.execute(
                    text(
                        "SELECT table_name FROM information_schema.tables WHERE table_schema = :schema "
                        "AND table_name IN ('companies', 'networks', 'title_companies', 'title_networks', "
                        "'title_countries')"
                    ),
                    {"schema": schema},
                )
                .scalars()
                .all()
            )
        assert "original_language" not in columns
        assert tables == []

        _alembic(schema, "upgrade", _AFTER)
        assert _facts(engine) == facts
        engine.dispose()
    finally:
        with admin.begin() as conn:
            conn.execute(text(f'DROP SCHEMA IF EXISTS "{schema}" CASCADE'))
        admin.dispose()
