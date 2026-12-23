#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/23 13:25:41.497490
Revised: 2026/12/23 13:25:41.497490

a library entry remembers the edition an import named while Open Library was down

Revision ID: 8c3f1a6e2d97
Revises: 5e2a9d74c1b8
"""

from collections.abc import Sequence

import sqlalchemy as sa
from alembic import op

# revision identifiers, used by Alembic.
revision: str = "8c3f1a6e2d97"
down_revision: str | Sequence[str] | None = "5e2a9d74c1b8"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None


def upgrade() -> None:
    op.add_column("media_items", sa.Column("wanted_edition_id", sa.String(length=20), nullable=True))


def downgrade() -> None:
    op.drop_column("media_items", "wanted_edition_id")
