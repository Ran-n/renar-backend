#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/30 21:45:55.022738
Revised: 2026/12/01 10:28:38.148877

admin accounts

Admin becomes a role on ordinary renar accounts instead of one shared login
in .env: ``admin_accounts`` holds each account's role (admin or moderator),
its encrypted authenticator secret, the secret's version and the replay
guard. Deleting a user deletes its row.

Downgrade drops the table: roles granted meanwhile are lost, and the shared
.env login is what the panel uses until the sign-in item lands.

Revision ID: 7f5b669a8ed6
Revises: d6d9719582e2
Create Date: 2026-11-30 00:00:00.000000

"""

from collections.abc import Sequence

import sqlalchemy as sa
from alembic import op

# revision identifiers, used by Alembic.
revision: str = "7f5b669a8ed6"
down_revision: str | Sequence[str] | None = "d6d9719582e2"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None


def upgrade() -> None:
    op.create_table(
        "admin_accounts",
        sa.Column("user_id", sa.Integer(), sa.ForeignKey("users.id", ondelete="CASCADE"), primary_key=True),
        sa.Column("role", sa.String(length=20), nullable=False),
        sa.Column("totp_secret_enc", sa.LargeBinary(), nullable=True),
        sa.Column("totp_version", sa.Integer(), server_default="0", nullable=False),
        sa.Column("totp_last_step", sa.BigInteger(), nullable=True),
        sa.Column("granted_at", sa.DateTime(timezone=True), nullable=False),
        sa.CheckConstraint("role IN ('admin', 'moderator')", name="ck_admin_accounts_role"),
    )


def downgrade() -> None:
    op.drop_table("admin_accounts")
