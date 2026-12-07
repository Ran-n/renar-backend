#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 09:46:09.460138
Revised: 2026/12/01 10:28:38.979369
"""

from collections.abc import Sequence

import sqlalchemy as sa
from alembic import op

# revision identifiers, used by Alembic.
revision: str = "e57cc2892872"
down_revision: str | Sequence[str] | None = "3507271b0c83"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None

# The cached TMDB details page (kind details, language en) holds the lists this
# revision reads. Each lateral set is guarded by jsonb_typeof, so a page without
# the key, or with a malformed entry, contributes nothing.
_DETAILS = "FROM tmdb_cache AS tc CROSS JOIN LATERAL jsonb_array_elements(tc.payload->'{key}') AS c(value)"
_GUARDS = """
    WHERE tc.kind = 'details' AND tc.language = 'en'
      AND jsonb_typeof(tc.payload->'{key}') = 'array'
      AND jsonb_typeof(c.value->'id') = 'number'
      AND jsonb_typeof(c.value->'name') = 'string'
"""


def _entries(key: str) -> str:
    return f"""
    WITH entries AS (
        SELECT tc.title_id, (c.value->>'id')::int AS tmdb_id, left(c.value->>'name', 200) AS name
        {_DETAILS.format(key=key)}
        {_GUARDS.format(key=key)}
    )
    """


def _backfill_organisations(table: str, link: str, key: str) -> list[str]:
    """Insert the companies or networks found in the cache, then the title links."""
    entity = "companies" if table == "companies" else "networks"
    link_table = "title_companies" if table == "companies" else "title_networks"
    link_column = "company_id" if table == "companies" else "network_id"
    return [
        f"""
        {_entries(key)}
        INSERT INTO {entity} (tmdb_id, name)
        SELECT DISTINCT ON (tmdb_id) tmdb_id, name FROM entries
        ON CONFLICT (tmdb_id) DO NOTHING
        """,
        f"""
        {_entries(key)}
        INSERT INTO {link_table} (title_id, {link_column})
        SELECT DISTINCT e.title_id, o.id FROM entries AS e JOIN {entity} AS o ON o.tmdb_id = e.tmdb_id
        ON CONFLICT DO NOTHING
        """,
    ]


# Size reason: an applied migration's table definitions, one after another; frozen history, not refactored.
def upgrade() -> None:
    op.create_table(
        "companies",
        sa.Column("id", sa.Integer(), primary_key=True),
        sa.Column("tmdb_id", sa.Integer(), nullable=False),
        sa.Column("name", sa.String(200), nullable=False),
    )
    op.create_index("ix_companies_tmdb_id", "companies", ["tmdb_id"], unique=True)
    op.create_table(
        "networks",
        sa.Column("id", sa.Integer(), primary_key=True),
        sa.Column("tmdb_id", sa.Integer(), nullable=False),
        sa.Column("name", sa.String(200), nullable=False),
    )
    op.create_index("ix_networks_tmdb_id", "networks", ["tmdb_id"], unique=True)
    op.create_table(
        "title_companies",
        sa.Column("title_id", sa.Integer(), sa.ForeignKey("titles.id"), primary_key=True),
        sa.Column("company_id", sa.Integer(), sa.ForeignKey("companies.id"), primary_key=True),
    )
    op.create_index("ix_title_companies_company_id", "title_companies", ["company_id"])
    op.create_table(
        "title_networks",
        sa.Column("title_id", sa.Integer(), sa.ForeignKey("titles.id"), primary_key=True),
        sa.Column("network_id", sa.Integer(), sa.ForeignKey("networks.id"), primary_key=True),
    )
    op.create_index("ix_title_networks_network_id", "title_networks", ["network_id"])
    op.create_table(
        "title_countries",
        sa.Column("title_id", sa.Integer(), sa.ForeignKey("titles.id"), primary_key=True),
        sa.Column("country_code", sa.String(2), primary_key=True),
    )
    op.create_index("ix_title_countries_country_code", "title_countries", ["country_code"])
    op.add_column("titles", sa.Column("original_language", sa.String(10), nullable=True))

    op.execute(
        """
        UPDATE titles AS t
        SET original_language = left(tc.payload->>'original_language', 10)
        FROM tmdb_cache AS tc
        WHERE tc.title_id = t.id AND tc.kind = 'details' AND tc.language = 'en'
          AND jsonb_typeof(tc.payload->'original_language') = 'string'
          AND tc.payload->>'original_language' <> ''
        """
    )
    for sql in _backfill_organisations("companies", "title_companies", "production_companies"):
        op.execute(sql)
    for sql in _backfill_organisations("networks", "title_networks", "networks"):
        op.execute(sql)
    # films: production_countries objects; shows: origin_country codes
    op.execute(
        """
        INSERT INTO title_countries (title_id, country_code)
        SELECT DISTINCT tc.title_id, upper(c.value->>'iso_3166_1')
        FROM tmdb_cache AS tc
        JOIN titles AS t ON t.id = tc.title_id AND t.media_type = 'film'
        CROSS JOIN LATERAL jsonb_array_elements(tc.payload->'production_countries') AS c(value)
        WHERE tc.kind = 'details' AND tc.language = 'en'
          AND jsonb_typeof(tc.payload->'production_countries') = 'array'
          AND jsonb_typeof(c.value->'iso_3166_1') = 'string'
          AND length(c.value->>'iso_3166_1') = 2
        ON CONFLICT DO NOTHING
        """
    )
    op.execute(
        """
        INSERT INTO title_countries (title_id, country_code)
        SELECT DISTINCT tc.title_id, upper(c.value #>> '{}')
        FROM tmdb_cache AS tc
        JOIN titles AS t ON t.id = tc.title_id AND t.media_type <> 'film'
        CROSS JOIN LATERAL jsonb_array_elements(tc.payload->'origin_country') AS c(value)
        WHERE tc.kind = 'details' AND tc.language = 'en'
          AND jsonb_typeof(tc.payload->'origin_country') = 'array'
          AND jsonb_typeof(c.value) = 'string'
          AND length(c.value #>> '{}') = 2
        ON CONFLICT DO NOTHING
        """
    )


def downgrade() -> None:
    op.drop_column("titles", "original_language")
    op.drop_index("ix_title_countries_country_code", table_name="title_countries")
    op.drop_table("title_countries")
    op.drop_index("ix_title_networks_network_id", table_name="title_networks")
    op.drop_table("title_networks")
    op.drop_index("ix_title_companies_company_id", table_name="title_companies")
    op.drop_table("title_companies")
    op.drop_index("ix_networks_tmdb_id", table_name="networks")
    op.drop_table("networks")
    op.drop_index("ix_companies_tmdb_id", table_name="companies")
    op.drop_table("companies")
