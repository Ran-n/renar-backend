#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/23 13:07:54.936534
Revised: 2026/12/23 13:31:52.089334

closed-test testers: the addresses waiting for an account, and when an account got the tester perks

Revision ID: 8c3f0e6b21d7
Revises: 8c3f1a6e2d97
"""

from collections.abc import Sequence

import sqlalchemy as sa
from alembic import op

# revision identifiers, used by Alembic.
revision: str = "8c3f0e6b21d7"
down_revision: str | Sequence[str] | None = "8c3f1a6e2d97"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None


def upgrade() -> None:
    op.create_table(
        "tester_invites",
        sa.Column("email", sa.String(length=255), nullable=False),
        sa.Column("created_at", sa.DateTime(timezone=True), nullable=False),
        sa.CheckConstraint("email = lower(btrim(email))", name="ck_tester_invites_email_normalized"),
        sa.PrimaryKeyConstraint("email"),
    )
    op.add_column("users", sa.Column("tester_since", sa.DateTime(timezone=True), nullable=True))


def downgrade() -> None:
    op.drop_column("users", "tester_since")
    op.drop_table("tester_invites")
