#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 09:20:52.731468
Revised: 2026/12/01 10:28:38.904166

episode runtime

Each episode keeps its own runtime (item 62): ``episodes.runtime_minutes``,
positive or NULL. Episodes already stored are filled from the cached TMDB
season pages (``tmdb_cache``, kind ``season``, language ``en``): each episode
takes the runtime its cached page gives, when that is positive.

Downgrade drops the column, and with it every runtime recorded.

Revision ID: e3a7c5b2d9f4
Revises: d4f1a8c3e9b2
Create Date: 2026-12-01 15:10:00.000000

"""

from collections.abc import Sequence

import sqlalchemy as sa
from alembic import op

# revision identifiers, used by Alembic.
revision: str = "e3a7c5b2d9f4"
down_revision: str | Sequence[str] | None = "d4f1a8c3e9b2"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None


def upgrade() -> None:
    op.add_column("episodes", sa.Column("runtime_minutes", sa.Integer(), nullable=True))
    op.create_check_constraint("ck_episode_runtime_positive", "episodes", "runtime_minutes > 0")
    op.execute(
        """
        UPDATE episodes AS e
        SET runtime_minutes = x.runtime
        FROM (
            SELECT c.title_id, c.season, (ep.value->>'episode_number')::int AS episode_number,
                   round((ep.value->>'runtime')::numeric)::int AS runtime
            FROM tmdb_cache AS c
            CROSS JOIN LATERAL jsonb_array_elements(c.payload->'episodes') AS ep(value)
            WHERE c.kind = 'season'
              AND c.language = 'en'
              AND jsonb_typeof(c.payload->'episodes') = 'array'
              AND jsonb_typeof(ep.value->'episode_number') = 'number'
              AND jsonb_typeof(ep.value->'runtime') = 'number'
              AND (ep.value->>'runtime')::numeric > 0
        ) AS x
        WHERE e.title_id = x.title_id
          AND e.season = x.season
          AND e.episode_number = x.episode_number
        """
    )


def downgrade() -> None:
    op.drop_constraint("ck_episode_runtime_positive", "episodes", type_="check")
    op.drop_column("episodes", "runtime_minutes")
