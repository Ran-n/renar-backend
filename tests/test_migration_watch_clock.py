#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 11:22:01.894913
Revised: 2026/12/07 15:39:17.128947

Migrations b7d2e4f19a6c (item 59, each watch's offset from UTC) and d4f1a8c3e9b2 (item 61,
where each watch date comes from), with data: existing watches keep their rows and get no
offset and no origin, the offset check refuses values past 14 hours, and downgrade then
upgrade again keeps every watch.
"""

from datetime import UTC, datetime

import pytest
from _alembic_schema import alembic, throwaway_schema
from sqlalchemy import insert, text
from sqlalchemy.exc import IntegrityError

from renar_backend.database import Base

pytestmark = pytest.mark.regression

_BEFORE = "5a1c9e7d3b20"
_OFFSET = "b7d2e4f19a6c"
_ORIGIN = "d4f1a8c3e9b2"


def _seed(engine) -> None:
    meta = Base.metadata
    with engine.begin() as conn:
        user_id = conn.execute(
            insert(meta.tables["users"]).values(username="clock", email="clock@example.com", password_hash="x")
        ).inserted_primary_key[0]
        title_id = conn.execute(
            insert(meta.tables["titles"]).values(media_type="tv_show", title="Clock", title_key="clock")
        ).inserted_primary_key[0]
        item_id = conn.execute(
            insert(meta.tables["media_items"]).values(user_id=user_id, title_id=title_id, status="watching")
        ).inserted_primary_key[0]
        when = datetime(2024, 1, 1, 22, 30, tzinfo=UTC)
        conn.execute(
            text("INSERT INTO episode_watches (media_item_id, season, episode, watched_at) VALUES (:i, 1, 1, :w)"),
            {"i": item_id, "w": when},
        )
        conn.execute(
            text("INSERT INTO watch_events (media_item_id, season, episode, watched_at) VALUES (:i, 1, 1, :w)"),
            {"i": item_id, "w": when},
        )


def _columns(engine, schema: str, table: str) -> set[str]:
    with engine.connect() as conn:
        rows = conn.execute(
            text("SELECT column_name FROM information_schema.columns WHERE table_schema = :s AND table_name = :t"),
            {"s": schema, "t": table},
        )
        return set(rows.scalars())


def _watches(engine, columns: str) -> list[tuple]:
    with engine.connect() as conn:
        return [
            tuple(row)
            for table in ("episode_watches", "watch_events")
            for row in conn.execute(text(f"SELECT {columns} FROM {table}"))  # fixed names, nothing from outside
        ]


def test_existing_watches_get_no_offset_and_no_origin_and_round_trip():
    with throwaway_schema() as (schema, engine):
        alembic(schema, "upgrade", _BEFORE)
        _seed(engine)
        alembic(schema, "upgrade", _ORIGIN)
        assert _watches(engine, "utc_offset_minutes, date_origin") == [(None, None), (None, None)]
        with engine.begin() as conn:
            conn.execute(text("UPDATE episode_watches SET utc_offset_minutes = 840, date_origin = 'bulk'"))
        with pytest.raises(IntegrityError), engine.begin() as conn:
            conn.execute(text("UPDATE watch_events SET utc_offset_minutes = 841"))

        alembic(schema, "downgrade", _OFFSET)
        assert "date_origin" not in _columns(engine, schema, "episode_watches")
        assert _watches(engine, "utc_offset_minutes") == [(840,), (None,)]
        alembic(schema, "downgrade", _BEFORE)
        assert "utc_offset_minutes" not in _columns(engine, schema, "watch_events")
        assert len(_watches(engine, "season")) == 2

        alembic(schema, "upgrade", _ORIGIN)
        assert _watches(engine, "utc_offset_minutes, date_origin") == [(None, None), (None, None)]
