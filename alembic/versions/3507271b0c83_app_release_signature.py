#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 09:41:52.051891
Revised: 2026/12/01 10:28:37.780003
"""

from collections.abc import Sequence

import sqlalchemy as sa
from alembic import op

# revision identifiers, used by Alembic.
revision: str = "3507271b0c83"
down_revision: str | Sequence[str] | None = "d467456a3a72"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None


def upgrade() -> None:
    # Nullable: releases uploaded before signatures were kept have none, and the app refuses them.
    op.add_column("app_releases", sa.Column("signature", sa.String(2048), nullable=True))


def downgrade() -> None:
    # Drops every stored signature; the APKs themselves are untouched.
    op.drop_column("app_releases", "signature")
