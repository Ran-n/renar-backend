#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/09 16:04:11.587558
Revised: 2026/12/09 16:04:11.587558

username check per minute

``site_settings.username_check_per_minute``: how many live username checks
(GET /auth/username-available) one IP may make a minute, apart from the sign-in
and registration budget. Existing settings get the default, 60.

Downgrade drops the column.

Revision ID: 4babb592e704
Revises: 872c8f8d95b8
Create Date: 2026-12-09 17:00:00.000000

"""

from collections.abc import Sequence

import sqlalchemy as sa
from alembic import op

# revision identifiers, used by Alembic.
revision: str = "4babb592e704"
down_revision: str | Sequence[str] | None = "872c8f8d95b8"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None


def upgrade() -> None:
    op.add_column(
        "site_settings", sa.Column("username_check_per_minute", sa.Integer(), nullable=False, server_default="60")
    )


def downgrade() -> None:
    op.drop_column("site_settings", "username_check_per_minute")
