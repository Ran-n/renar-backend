#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 08:51:58.637029
Revised: 2026/12/01 10:28:38.583548

admin devices

Phones paired with admin accounts: ``admin_devices`` holds each phone's
name, its P-256 public key (DER), when it was paired and last used. Deleted
with the account's role.

Downgrade drops the table: every paired phone has to pair again.

Revision ID: c9630a089934
Revises: c537e2264255
Create Date: 2026-12-01 00:00:00.000000

"""

from collections.abc import Sequence

import sqlalchemy as sa
from alembic import op

# revision identifiers, used by Alembic.
revision: str = "c9630a089934"
down_revision: str | Sequence[str] | None = "c537e2264255"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None


def upgrade() -> None:
    op.create_table(
        "admin_devices",
        sa.Column("id", sa.Integer(), primary_key=True),
        sa.Column(
            "user_id",
            sa.Integer(),
            sa.ForeignKey("admin_accounts.user_id", ondelete="CASCADE"),
            nullable=False,
        ),
        sa.Column("name", sa.String(length=60), nullable=False),
        sa.Column("public_key", sa.LargeBinary(), nullable=False),
        sa.Column("created_at", sa.DateTime(timezone=True), nullable=False),
        sa.Column("last_used_at", sa.DateTime(timezone=True), nullable=True),
    )
    op.create_index("ix_admin_devices_user_id", "admin_devices", ["user_id"])


def downgrade() -> None:
    op.drop_index("ix_admin_devices_user_id", table_name="admin_devices")
    op.drop_table("admin_devices")
