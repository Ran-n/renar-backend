#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/23 12:34:11.989956
Revised: 2026/12/23 12:34:11.989956

a deleted account's comments stay as empty placeholders while other people's replies hang from them

Revision ID: 5e2a9d74c1b8
Revises: 4b7d1c92e6a0

A placeholder is a comment with no user_id and no text. The downgrade deletes the placeholders with everything beneath
them, which is what deleting an account did before.
"""

from collections.abc import Sequence

import sqlalchemy as sa
from alembic import op

# revision identifiers, used by Alembic.
revision: str = "5e2a9d74c1b8"
down_revision: str | Sequence[str] | None = "4b7d1c92e6a0"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None

_UNDER_PLACEHOLDERS = """
    CREATE TEMPORARY TABLE doomed_comments ON COMMIT DROP AS
    WITH RECURSIVE doomed AS (
        SELECT id FROM comments WHERE user_id IS NULL
        UNION
        SELECT c.id FROM comments c JOIN doomed d ON c.parent_id = d.id
    )
    SELECT id FROM doomed
"""


def upgrade() -> None:
    op.alter_column("comments", "user_id", existing_type=sa.Integer(), nullable=True)
    op.create_check_constraint("ck_comments_placeholder_empty", "comments", "user_id IS NOT NULL OR text = ''")


def downgrade() -> None:
    op.execute(_UNDER_PLACEHOLDERS)
    for table in ("comment_likes", "comment_reports"):
        op.execute(f"DELETE FROM {table} WHERE comment_id IN (SELECT id FROM doomed_comments)")
    # one statement: the parent_id key is checked at its end, so the order of the rows doesn't matter
    op.execute("DELETE FROM comments WHERE id IN (SELECT id FROM doomed_comments)")
    op.drop_constraint("ck_comments_placeholder_empty", "comments", type_="check")
    op.alter_column("comments", "user_id", existing_type=sa.Integer(), nullable=False)
