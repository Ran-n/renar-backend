#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 10:40:00.000000
Revised: 2026/12/07 15:39:17.066325

Migration 78e8c2a94e02 (item 65): the cached credits (cast, a film's
directors) and the cached details' created_by become title_people rows; the
cast is capped at 20 and keeps TMDB's order; malformed entries contribute
nothing. Downgrade removes the tables and the enum, and upgrade again refills
them from the same cache. Runs the real alembic history in child processes
against a throwaway schema.
"""

from datetime import UTC, datetime

import pytest
from sqlalchemy import text

pytestmark = pytest.mark.regression

_BEFORE = "e57cc2892872"
_AFTER = "78e8c2a94e02"

CREDITS_PAGE = {
    "cast": [{"id": 1, "name": "Ana", "character": "Lead", "profile_path": "/a.jpg"}, "junk"]
    + [{"id": 100 + n, "name": f"Extra {n}", "character": f"Part {n}"} for n in range(25)],
    "crew": [{"id": 2, "name": "Dir", "job": "Director"}, {"id": 3, "name": "Ed", "job": "Editor"}],
}
SHOW_DETAILS = {"created_by": [{"id": 4, "name": "Cora"}, {"name": "no id"}]}


def _people(engine) -> list[tuple]:
    with engine.connect() as conn:
        rows = conn.execute(
            text(
                "SELECT tp.title_id, p.tmdb_id, tp.role::text, tp.position, tp.character "
                "FROM title_people tp JOIN people p ON p.id = tp.person_id ORDER BY 1, 3, 4"
            )
        ).all()
    return [tuple(row) for row in rows]


def test_cached_credits_and_creators_fill_people_and_round_trip(scratch):
    scratch.migrate("upgrade", _BEFORE)
    film_id = scratch.insert("titles", media_type="film", title="Film", title_key="film")
    show_id = scratch.insert("titles", media_type="tv_show", title="Show", title_key="show")
    solo = {"cast": [{"id": 5, "name": "Solo", "character": "Host"}], "crew": []}
    for title_id, kind, payload in (
        (film_id, "credits", CREDITS_PAGE),
        (show_id, "credits", solo),
        (show_id, "details", SHOW_DETAILS),
    ):
        scratch.insert(
            "tmdb_cache", title_id=title_id, kind=kind, season=-1, language="en", payload=payload,
            fetched_at=datetime.now(UTC),
        )  # fmt: skip

    scratch.migrate("upgrade", _AFTER)
    people = _people(scratch.engine)
    film_cast = [row[1:] for row in people if row[0] == film_id and row[2] == "cast"]
    assert film_cast[:2] == [(1, "cast", 0, "Lead"), (100, "cast", 1, "Part 0")]
    assert len(film_cast) == 20  # capped; the junk entry is skipped
    assert [row[1:] for row in people if row[0] == film_id and row[2] == "director"] == [(2, "director", 0, None)]
    assert not [row for row in people if row[0] == film_id and row[1] == 3]  # the editor is crew, not stored
    assert [row[1:] for row in people if row[0] == show_id] == [(5, "cast", 0, "Host"), (4, "creator", 0, None)]

    scratch.migrate("downgrade", _BEFORE)
    assert not scratch.has_table("people") and not scratch.has_table("title_people")
    assert not scratch.has_type("personrole")

    scratch.migrate("upgrade", _AFTER)
    assert _people(scratch.engine) == people
