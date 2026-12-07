#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 10:05:00.000000
Revised: 2026/12/07 15:39:16.942541

Migration e57cc2892872 (item 64): the cached TMDB details pages fill each
title's original language, countries, companies and networks; malformed
entries and pages without the lists contribute nothing; downgrade removes the
tables and the column, and upgrade again refills them from the same cache.
Runs the real alembic history in child processes against a throwaway schema.
"""

from datetime import UTC, datetime

import pytest
from sqlalchemy import text

pytestmark = pytest.mark.regression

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


def test_cached_details_fill_language_countries_companies_and_networks_and_round_trip(scratch):
    scratch.migrate("upgrade", _BEFORE)
    film_id = scratch.insert("titles", media_type="film", title="Film", title_key="film")
    show_id = scratch.insert("titles", media_type="tv_show", title="Show", title_key="show")
    bare_id = scratch.insert("titles", media_type="film", title="Bare", title_key="bare")
    for title_id, payload in ((film_id, FILM_PAGE), (show_id, SHOW_PAGE), (bare_id, {"title": "no lists here"})):
        scratch.insert(
            "tmdb_cache", title_id=title_id, kind="details", season=-1, language="en", payload=payload,
            fetched_at=datetime.now(UTC),
        )  # fmt: skip

    scratch.migrate("upgrade", _AFTER)
    facts = _facts(scratch.engine)
    assert facts["languages"] == {film_id: "fr", show_id: "en", bare_id: None}
    assert facts["countries"] == [(film_id, "FR"), (film_id, "US"), (show_id, "GB"), (show_id, "US")]
    assert facts["companies"] == [(film_id, 1, "Studio One"), (film_id, 2, "Studio Two"), (show_id, 1, "Studio One")]
    assert facts["networks"] == [(show_id, 10, "Channel Ten")]

    scratch.migrate("downgrade", _BEFORE)
    assert "original_language" not in scratch.columns("titles")
    for table in ("companies", "networks", "title_companies", "title_networks", "title_countries"):
        assert not scratch.has_table(table)

    scratch.migrate("upgrade", _AFTER)
    assert _facts(scratch.engine) == facts
