#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 08:58:18.869991
Revised: 2026/12/01 10:28:38.312456

watch utc offset

Each watch remembers the caller's offset from UTC when it was made (item 59):
``utc_offset_minutes`` on ``episode_watches`` and ``watch_events``, between
-840 and 840, NULL when unknown. Existing rows stay NULL: their clock is
not known, and it is not guessed.

Downgrade drops the two columns, and with them every offset recorded.

Revision ID: b7d2e4f19a6c
Revises: 5a1c9e7d3b20
Create Date: 2026-12-01 11:05:00.000000

"""

from collections.abc import Sequence

import sqlalchemy as sa
from alembic import op

# revision identifiers, used by Alembic.
revision: str = "b7d2e4f19a6c"
down_revision: str | Sequence[str] | None = "5a1c9e7d3b20"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None

_RANGE = "utc_offset_minutes BETWEEN -840 AND 840"


def upgrade() -> None:
    for table, check in (
        ("episode_watches", "ck_episode_watch_utc_offset_range"),
        ("watch_events", "ck_watch_event_utc_offset_range"),
    ):
        op.add_column(table, sa.Column("utc_offset_minutes", sa.SmallInteger(), nullable=True))
        op.create_check_constraint(check, table, _RANGE)


def downgrade() -> None:
    for table, check in (
        ("watch_events", "ck_watch_event_utc_offset_range"),
        ("episode_watches", "ck_episode_watch_utc_offset_range"),
    ):
        op.drop_constraint(check, table, type_="check")
        op.drop_column(table, "utc_offset_minutes")
