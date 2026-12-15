#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/10 06:05:47.575434
Revised: 2026/12/10 06:05:47.575434

book editions

Each reader's edition of a book (item 76): ``editions`` holds one row per
Open Library edition a reader has (page count, ISBNs, publisher, year,
language, cover; the ISBN-13 unique), and each library entry may point at
one (``media_items.edition_id``, set to NULL when the edition goes) with how
it was chosen (``editionsource``: guess, picked, isbn). Downgrade drops them.

Revision ID: d81368c5a387
Revises: 033209cf2ffb
Create Date: 2026-12-10 14:00:00.000000

"""

from collections.abc import Sequence

import sqlalchemy as sa
from alembic import op

# revision identifiers, used by Alembic.
revision: str = "d81368c5a387"
down_revision: str | Sequence[str] | None = "033209cf2ffb"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None

_SOURCE = sa.Enum("guess", "picked", "isbn", name="editionsource")


def upgrade() -> None:
    op.create_table(
        "editions",
        sa.Column("id", sa.Integer(), primary_key=True),
        sa.Column("title_id", sa.Integer(), sa.ForeignKey("titles.id", ondelete="CASCADE"), nullable=False),
        sa.Column("openlibrary_edition_id", sa.String(length=20), nullable=False, unique=True),
        sa.Column("isbn_13", sa.String(length=13), nullable=True, unique=True),
        sa.Column("isbn_10", sa.String(length=10), nullable=True),
        sa.Column("page_count", sa.Integer(), nullable=True),
        sa.Column("publisher", sa.String(length=300), nullable=True),
        sa.Column("publish_year", sa.Integer(), nullable=True),
        sa.Column("language", sa.String(length=3), nullable=True),
        sa.Column("cover_id", sa.Integer(), nullable=True),
        sa.CheckConstraint("page_count > 0", name="ck_edition_page_count_positive"),
    )
    op.create_index("ix_editions_title_id", "editions", ["title_id"])
    _SOURCE.create(op.get_bind(), checkfirst=True)
    op.add_column(
        "media_items",
        sa.Column("edition_id", sa.Integer(), sa.ForeignKey("editions.id", ondelete="SET NULL"), nullable=True),
    )
    op.add_column("media_items", sa.Column("edition_source", _SOURCE, nullable=True))
    op.create_index("ix_media_items_edition_id", "media_items", ["edition_id"])


def downgrade() -> None:
    op.drop_index("ix_media_items_edition_id", table_name="media_items")
    op.drop_column("media_items", "edition_source")
    op.drop_column("media_items", "edition_id")
    _SOURCE.drop(op.get_bind(), checkfirst=True)
    op.drop_index("ix_editions_title_id", table_name="editions")
    op.drop_table("editions")
