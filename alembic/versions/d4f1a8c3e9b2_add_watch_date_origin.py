#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 09:18:09.636881
Revised: 2026/12/01 10:28:38.749378

watch date origin

Each watch records how its date came about (item 61): the enum ``dateorigin``
(marked, bulk, edited, imported, assumed) and the column ``date_origin`` on
``episode_watches`` and ``watch_events``. Existing rows stay NULL, meaning
"recorded before this was kept": their origin is not guessed.

Downgrade drops both columns and the type: every origin recorded meanwhile
is lost.

Revision ID: d4f1a8c3e9b2
Revises: b7d2e4f19a6c
Create Date: 2026-12-01 14:00:00.000000

"""

from collections.abc import Sequence

import sqlalchemy as sa
from alembic import op
from sqlalchemy.dialects import postgresql

# revision identifiers, used by Alembic.
revision: str = "d4f1a8c3e9b2"
down_revision: str | Sequence[str] | None = "b7d2e4f19a6c"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None

_ORIGINS = ("marked", "bulk", "edited", "imported", "assumed")


def upgrade() -> None:
    origin = postgresql.ENUM(*_ORIGINS, name="dateorigin", create_type=False)
    origin.create(op.get_bind(), checkfirst=True)
    for table in ("episode_watches", "watch_events"):
        op.add_column(table, sa.Column("date_origin", origin, nullable=True))


def downgrade() -> None:
    for table in ("watch_events", "episode_watches"):
        op.drop_column(table, "date_origin")
    op.execute("DROP TYPE IF EXISTS dateorigin")
