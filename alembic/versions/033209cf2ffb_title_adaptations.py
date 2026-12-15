#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 05:58:09.841391
Revised: 2026/12/10 05:58:09.841391

title adaptations

Which films and series are based on which books (item 75), from Wikidata:
``title_adaptations`` holds one row per (book, screen title) pair with how
the screen work is based on the book (``adaptationmatch``: direct, part,
whole) and when the pair was fetched; ``titles.adaptations_checked_at`` says
when a title's side was last asked. Downgrade drops both and the enum.

Revision ID: 033209cf2ffb
Revises: 7a1b1bf45f01
Create Date: 2026-12-10 13:00:00.000000

"""

from collections.abc import Sequence

import sqlalchemy as sa
from alembic import op

# revision identifiers, used by Alembic.
revision: str = "033209cf2ffb"
down_revision: str | Sequence[str] | None = "7a1b1bf45f01"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None

_MATCH = sa.Enum("direct", "part", "whole", name="adaptationmatch")


def upgrade() -> None:
    op.add_column("titles", sa.Column("adaptations_checked_at", sa.DateTime(timezone=True), nullable=True))
    op.create_table(
        "title_adaptations",
        sa.Column("source_title_id", sa.Integer(), sa.ForeignKey("titles.id", ondelete="CASCADE"), primary_key=True),
        sa.Column(
            "adaptation_title_id", sa.Integer(), sa.ForeignKey("titles.id", ondelete="CASCADE"), primary_key=True
        ),
        sa.Column("match", _MATCH, nullable=False),
        sa.Column("fetched_at", sa.DateTime(timezone=True), nullable=False),
        sa.CheckConstraint("source_title_id <> adaptation_title_id", name="ck_title_adaptation_two_titles"),
    )
    op.create_index("ix_title_adaptations_adaptation_title_id", "title_adaptations", ["adaptation_title_id"])


def downgrade() -> None:
    op.drop_index("ix_title_adaptations_adaptation_title_id", table_name="title_adaptations")
    op.drop_table("title_adaptations")
    _MATCH.drop(op.get_bind(), checkfirst=True)
    op.drop_column("titles", "adaptations_checked_at")
