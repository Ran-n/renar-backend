#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 10:18:05.858213
Revised: 2026/12/01 10:28:38.233917
"""

from collections.abc import Sequence

import sqlalchemy as sa
from alembic import op
from sqlalchemy.dialects import postgresql

# revision identifiers, used by Alembic.
revision: str = "9cd265b31149"
down_revision: str | Sequence[str] | None = "78e8c2a94e02"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None

PLACE_TYPE = postgresql.ENUM("streaming", "cinema", "tv", "disc", "file", "other", name="watchplace", create_type=False)
# Frozen copy of the rule in models.py: a watch names a service exactly when its place is "streaming".
_PLACE_SERVICE_RULE = (
    "(place IS NULL AND provider_id IS NULL) "
    "OR (place = 'streaming' AND provider_id IS NOT NULL) "
    "OR (place IS NOT NULL AND place <> 'streaming' AND provider_id IS NULL)"
)
_WATCH_TABLES = (
    ("episode_watches", "ck_episode_watch_place_service"),
    ("watch_events", "ck_watch_event_place_service"),
)


def upgrade() -> None:
    PLACE_TYPE.create(op.get_bind(), checkfirst=False)
    op.create_table(
        "streaming_providers",
        sa.Column("id", sa.Integer(), primary_key=True),
        sa.Column("name", sa.String(100), nullable=False),
        sa.Column("logo_path", sa.String(300), nullable=True),
    )
    for table, check in _WATCH_TABLES:
        op.add_column(table, sa.Column("place", PLACE_TYPE, nullable=True))
        op.add_column(
            table,
            sa.Column("provider_id", sa.Integer(), sa.ForeignKey("streaming_providers.id"), nullable=True),
        )
        op.create_check_constraint(check, table, _PLACE_SERVICE_RULE)


def downgrade() -> None:
    for table, check in _WATCH_TABLES:
        op.drop_constraint(check, table, type_="check")
        op.drop_column(table, "provider_id")
        op.drop_column(table, "place")
    op.drop_table("streaming_providers")
    PLACE_TYPE.drop(op.get_bind(), checkfirst=True)
