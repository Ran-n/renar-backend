#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 09:57:51.132878
Revised: 2026/12/01 10:28:38.668367

legal notices

``legal_notices``: one row per account told that the legal texts dated
``document_date`` changed (legal_notices.py), with the date they apply to
it, when the in-app notice and the e-mail went out. Deleted with the
account.

Downgrade drops the table: a later send would tell everyone again.

Revision ID: d467456a3a72
Revises: bdf88cc997c5
Create Date: 2026-12-01 09:29:53.416391

"""

from collections.abc import Sequence

import sqlalchemy as sa
from alembic import op

# revision identifiers, used by Alembic.
revision: str = "d467456a3a72"
down_revision: str | Sequence[str] | None = "bdf88cc997c5"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None


def upgrade() -> None:
    op.create_table(
        "legal_notices",
        sa.Column("user_id", sa.Integer(), sa.ForeignKey("users.id", ondelete="CASCADE"), primary_key=True),
        sa.Column("document_date", sa.Date(), primary_key=True),
        sa.Column("applies_on", sa.Date(), nullable=False),
        sa.Column("notified_at", sa.DateTime(timezone=True), nullable=True),
        sa.Column("emailed_at", sa.DateTime(timezone=True), nullable=True),
        sa.Column("created_at", sa.DateTime(timezone=True), nullable=False),
    )


def downgrade() -> None:
    op.drop_table("legal_notices")
