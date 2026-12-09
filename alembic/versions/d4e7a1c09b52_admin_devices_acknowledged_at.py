#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/09 10:11:40.147809
Revised: 2026/12/09 10:41:11.209784

admin devices acknowledged at

``admin_devices.acknowledged_at``: when the admin said "It was me" to the
dashboard's new-phone notice for that phone, which then stops showing it.
Existing phones start unconfirmed (NULL), so a pairing from the last week
still shows until confirmed.

Downgrade drops the column: the notice shows again for a week after pairing.

Revision ID: d4e7a1c09b52
Revises: ebf19d9add86
Create Date: 2026-12-09 10:11:00.000000

"""

from collections.abc import Sequence

import sqlalchemy as sa
from alembic import op

# revision identifiers, used by Alembic.
revision: str = "d4e7a1c09b52"
down_revision: str | Sequence[str] | None = "ebf19d9add86"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None


def upgrade() -> None:
    op.add_column("admin_devices", sa.Column("acknowledged_at", sa.DateTime(timezone=True), nullable=True))


def downgrade() -> None:
    op.drop_column("admin_devices", "acknowledged_at")
