#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/13 21:35:34.463301
Revised: 2026/12/13 21:35:34.463301

people last seen

``people.last_seen_at``: when an answer last named a person. A credits answer
gives out Renar person ids without linking the people to a title, so the
daily cleanup now deletes a person no title links only once no answer has
named them for 30 days. Existing rows stay null, which the cleanup treats as
never seen, as before.

Downgrade drops the column.

Revision ID: 808dd9aa430d
Revises: 5b0083daab16
Create Date: 2026-12-13 22:00:00.000000

"""

from collections.abc import Sequence

import sqlalchemy as sa
from alembic import op

# revision identifiers, used by Alembic.
revision: str = "808dd9aa430d"
down_revision: str | Sequence[str] | None = "5b0083daab16"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None


def upgrade() -> None:
    op.add_column("people", sa.Column("last_seen_at", sa.DateTime(timezone=True), nullable=True))


def downgrade() -> None:
    op.drop_column("people", "last_seen_at")
