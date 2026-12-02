#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/30 23:19:29.149728
Revised: 2026/12/01 10:28:38.516601

admin recovery codes

One-time recovery codes for admin accounts: ``admin_recovery_codes`` holds
each code's BLAKE3 hash (never the code) and when it was used, and is
deleted with the account's role.

Downgrade drops the table: every code issued meanwhile stops working.

Revision ID: c537e2264255
Revises: 7f5b669a8ed6
Create Date: 2026-11-30 00:00:00.000000

"""

from collections.abc import Sequence

import sqlalchemy as sa
from alembic import op

# revision identifiers, used by Alembic.
revision: str = "c537e2264255"
down_revision: str | Sequence[str] | None = "7f5b669a8ed6"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None


def upgrade() -> None:
    op.create_table(
        "admin_recovery_codes",
        sa.Column("id", sa.Integer(), primary_key=True),
        sa.Column(
            "user_id",
            sa.Integer(),
            sa.ForeignKey("admin_accounts.user_id", ondelete="CASCADE"),
            nullable=False,
        ),
        sa.Column("code_hash", sa.String(length=64), nullable=False),
        sa.Column("used_at", sa.DateTime(timezone=True), nullable=True),
        sa.UniqueConstraint("user_id", "code_hash", name="uq_admin_recovery_code"),
    )


def downgrade() -> None:
    op.drop_table("admin_recovery_codes")
