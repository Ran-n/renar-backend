#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/23 13:31:10.880029
Revised: 2026/12/23 14:19:50.328557

a library entry keeps how known its title was when it was added, and a title its TMDB vote count

Revision ID: 2f7b9c4d1e65
Revises: b41d7e29c5a0

Titles take their count from the stored copy of TMDB's details, so an add right after the upgrade has one.
Entries already there stay unknown: nothing can say what the numbers were.
"""

from collections.abc import Sequence

import sqlalchemy as sa
from alembic import op

# revision identifiers, used by Alembic.
revision: str = "2f7b9c4d1e65"
down_revision: str | Sequence[str] | None = "b41d7e29c5a0"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None

_COLUMNS = (
    ("titles", "tmdb_vote_count", "ck_title_tmdb_vote_count"),
    ("media_items", "renar_trackers_at_add", "ck_media_item_renar_trackers_at_add"),
    ("media_items", "tmdb_votes_at_add", "ck_media_item_tmdb_votes_at_add"),
)
_STORED_VOTES = """
    UPDATE titles AS t SET tmdb_vote_count = (c.payload ->> 'vote_count')::int
    FROM tmdb_cache AS c
    WHERE c.title_id = t.id AND c.kind = 'details' AND c.language = 'en'
      AND c.payload ->> 'vote_count' ~ '^[0-9]{1,9}$'
"""


def upgrade() -> None:
    for table, column, check in _COLUMNS:
        op.add_column(table, sa.Column(column, sa.Integer(), nullable=True))
        op.create_check_constraint(check, table, f"{column} >= 0")
    op.execute(_STORED_VOTES)


def downgrade() -> None:
    for table, column, check in reversed(_COLUMNS):
        op.drop_constraint(check, table, type_="check")
        op.drop_column(table, column)
