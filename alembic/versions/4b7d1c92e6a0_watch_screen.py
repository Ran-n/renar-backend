#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/20 17:56:46.052748
Revised: 2026/12/20 17:56:46.052748

a watch's platform and its screen are two separate facts

Revision ID: 4b7d1c92e6a0
Revises: 3c6a0e8f41b9

`place` mixed the two ("streaming" or "tv", never both). `screen` takes the screens (tv, cinema); disc, file and other
were never screens and become services of tmdb/own_services.py, beside the streaming ones already in provider_id.
"""

from collections.abc import Sequence

import sqlalchemy as sa
from alembic import op
from sqlalchemy.dialects import postgresql

# revision identifiers, used by Alembic.
revision: str = "4b7d1c92e6a0"
down_revision: str | Sequence[str] | None = "3c6a0e8f41b9"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None

SCREEN_TYPE = postgresql.ENUM("tv", "computer", "tablet", "phone", "cinema", name="watchscreen", create_type=False)
PLACE_TYPE = postgresql.ENUM("streaming", "cinema", "tv", "disc", "file", "other", name="watchplace", create_type=False)
# Frozen copies: the ids own_services.py gives to what used to be places, and the old rule of models.py.
_OLD_PLACES = (("disc", 1_000_002, "Disc"), ("file", 1_000_003, "File"), ("other", 1_000_008, "Other"))
_OLD_RULE = (
    "(place IS NULL AND provider_id IS NULL) "
    "OR (place = 'streaming' AND provider_id IS NOT NULL) "
    "OR (place IS NOT NULL AND place <> 'streaming' AND provider_id IS NULL)"
)
_TABLES = (
    ("episode_watches", "ck_episode_watch_place_service"),
    ("watch_events", "ck_watch_event_place_service"),
)


def _run(statement: str, **values: object) -> None:
    op.get_bind().execute(sa.text(statement), values)


def upgrade() -> None:
    SCREEN_TYPE.create(op.get_bind(), checkfirst=False)
    for _place, service_id, name in _OLD_PLACES:
        _run(
            "INSERT INTO streaming_providers (id, name) VALUES (:id, :name) ON CONFLICT (id) DO NOTHING",
            id=service_id,
            name=name,
        )
    for table, check in _TABLES:
        op.drop_constraint(check, table, type_="check")
        op.add_column(table, sa.Column("screen", SCREEN_TYPE, nullable=True))
        _run(f"UPDATE {table} SET screen = place::text::watchscreen WHERE place IN ('tv', 'cinema')")
        for place, service_id, _name in _OLD_PLACES:
            _run(f"UPDATE {table} SET provider_id = :id WHERE place = '{place}'", id=service_id)
        op.drop_column(table, "place")
    PLACE_TYPE.drop(op.get_bind(), checkfirst=False)


def downgrade() -> None:
    """The old column holds one of the two: a watch with a platform keeps that one, else its screen. The screens and
    platforms it never had become "other"."""
    PLACE_TYPE.create(op.get_bind(), checkfirst=False)
    for table, check in _TABLES:
        op.add_column(table, sa.Column("place", PLACE_TYPE, nullable=True))
        for place, service_id, _name in _OLD_PLACES:
            _run(
                f"UPDATE {table} SET place = '{place}', provider_id = NULL WHERE provider_id = :id",
                id=service_id,
            )
        _run(f"UPDATE {table} SET place = 'other', provider_id = NULL WHERE provider_id > 1000000")
        _run(f"UPDATE {table} SET place = 'streaming' WHERE provider_id IS NOT NULL")
        _run(
            f"UPDATE {table} SET place = CASE WHEN screen IN ('tv', 'cinema') THEN screen::text ELSE 'other' END"
            "::watchplace WHERE place IS NULL AND screen IS NOT NULL"
        )
        op.drop_column(table, "screen")
        op.create_check_constraint(check, table, _OLD_RULE)
    _run("DELETE FROM streaming_providers WHERE id > 1000000")
    SCREEN_TYPE.drop(op.get_bind(), checkfirst=False)
