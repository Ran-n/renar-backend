#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 20:38:08.940363
Revised: 2026/12/10 20:38:08.940363

title ids: last seen and redirects

Every catalog result gets a Renar title id (item 84): ``titles.last_seen_at``
records the last answer that showed a title, so the daily cleanup can drop
the stubs nobody references and nobody has seen for 30 days.
``title_redirects`` keeps the id of a title merged away pointing at the one
that replaced it. ``old_id`` is deliberately not a foreign key: the row it
names is gone by design. Downgrade drops both.

Revision ID: 5b0083daab16
Revises: d81368c5a387
Create Date: 2026-12-10 16:00:00.000000

"""

from collections.abc import Sequence

import sqlalchemy as sa
from alembic import op

# revision identifiers, used by Alembic.
revision: str = "5b0083daab16"
down_revision: str | Sequence[str] | None = "d81368c5a387"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None


def upgrade() -> None:
    op.add_column("titles", sa.Column("last_seen_at", sa.DateTime(timezone=True), nullable=True))
    op.create_table(
        "title_redirects",
        sa.Column("old_id", sa.Integer(), primary_key=True),
        sa.Column("new_id", sa.Integer(), sa.ForeignKey("titles.id", ondelete="CASCADE"), nullable=False),
    )
    op.create_index("ix_title_redirects_new_id", "title_redirects", ["new_id"])


def downgrade() -> None:
    op.drop_index("ix_title_redirects_new_id", table_name="title_redirects")
    op.drop_table("title_redirects")
    op.drop_column("titles", "last_seen_at")
