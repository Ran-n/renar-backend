#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/14 03:01:11.301898
Revised: 2026/12/14 03:43:42.497107

decision new username

``moderation_decisions.new_username``: the name a username_reset gave the
account, recorded with the decision. Until now only the old name was kept, so
a resent statement of reasons could only name the account's current one,
which a later rename would have made wrong. Existing rows stay null: their
statement names no new name and a resend of one is refused.

Downgrade drops the column.

Revision ID: d5d8c47c1d0b
Revises: 808dd9aa430d
Create Date: 2026-12-14 12:00:00.000000

"""

from collections.abc import Sequence

import sqlalchemy as sa
from alembic import op

# revision identifiers, used by Alembic.
revision: str = "d5d8c47c1d0b"
down_revision: str | Sequence[str] | None = "808dd9aa430d"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None


def upgrade() -> None:
    op.add_column("moderation_decisions", sa.Column("new_username", sa.String(length=50), nullable=True))


def downgrade() -> None:
    op.drop_column("moderation_decisions", "new_username")
