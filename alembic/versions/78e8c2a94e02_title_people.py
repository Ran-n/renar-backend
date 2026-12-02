#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 10:05:49.049941
Revised: 2026/12/01 10:28:38.022283
"""

from collections.abc import Sequence

import sqlalchemy as sa
from alembic import op
from sqlalchemy.dialects import postgresql

# revision identifiers, used by Alembic.
revision: str = "78e8c2a94e02"
down_revision: str | Sequence[str] | None = "e57cc2892872"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None

ROLE_TYPE = postgresql.ENUM("cast", "director", "creator", name="personrole", create_type=False)

# Backfill from the cached pages (language en). Cast: the first 20 in TMDB's
# order; directors: a film's crew with job Director; creators: a show's
# created_by. Entries without a numeric id or a name are skipped.
_CAST = """
    WITH entries AS (
        SELECT tc.title_id, (c.value->>'id')::int AS tmdb_id, left(c.value->>'name', 200) AS name,
               left(c.value->>'profile_path', 300) AS profile_path,
               left(c.value->>'character', 300) AS character, (ROW_NUMBER() OVER (
                   PARTITION BY tc.title_id ORDER BY c.ord
               ) - 1)::int AS position,
               'cast'::personrole AS role
        FROM tmdb_cache AS tc
        CROSS JOIN LATERAL jsonb_array_elements(tc.payload->'cast') WITH ORDINALITY AS c(value, ord)
        WHERE tc.kind = 'credits' AND tc.language = 'en' AND tc.season = -1
          AND jsonb_typeof(tc.payload->'cast') = 'array'
          AND jsonb_typeof(c.value->'id') = 'number' AND jsonb_typeof(c.value->'name') = 'string'
    )
"""
_DIRECTORS = """
    WITH entries AS (
        SELECT tc.title_id, (c.value->>'id')::int AS tmdb_id, left(c.value->>'name', 200) AS name,
               left(c.value->>'profile_path', 300) AS profile_path, NULL::text AS character,
               (ROW_NUMBER() OVER (
                   PARTITION BY tc.title_id ORDER BY c.ord
               ) - 1)::int AS position, 'director'::personrole AS role
        FROM tmdb_cache AS tc
        JOIN titles AS t ON t.id = tc.title_id AND t.media_type = 'film'
        CROSS JOIN LATERAL jsonb_array_elements(tc.payload->'crew') WITH ORDINALITY AS c(value, ord)
        WHERE tc.kind = 'credits' AND tc.language = 'en' AND tc.season = -1
          AND jsonb_typeof(tc.payload->'crew') = 'array' AND c.value->>'job' = 'Director'
          AND jsonb_typeof(c.value->'id') = 'number' AND jsonb_typeof(c.value->'name') = 'string'
    )
"""
_CREATORS = """
    WITH entries AS (
        SELECT tc.title_id, (c.value->>'id')::int AS tmdb_id, left(c.value->>'name', 200) AS name,
               left(c.value->>'profile_path', 300) AS profile_path, NULL::text AS character,
               (ROW_NUMBER() OVER (
                   PARTITION BY tc.title_id ORDER BY c.ord
               ) - 1)::int AS position, 'creator'::personrole AS role
        FROM tmdb_cache AS tc
        JOIN titles AS t ON t.id = tc.title_id AND t.media_type <> 'film'
        CROSS JOIN LATERAL jsonb_array_elements(tc.payload->'created_by') WITH ORDINALITY AS c(value, ord)
        WHERE tc.kind = 'details' AND tc.language = 'en' AND tc.season = -1
          AND jsonb_typeof(tc.payload->'created_by') = 'array'
          AND jsonb_typeof(c.value->'id') = 'number' AND jsonb_typeof(c.value->'name') = 'string'
    )
"""


def upgrade() -> None:
    ROLE_TYPE.create(op.get_bind(), checkfirst=False)
    op.create_table(
        "people",
        sa.Column("id", sa.Integer(), primary_key=True),
        sa.Column("tmdb_id", sa.Integer(), nullable=False),
        sa.Column("name", sa.String(200), nullable=False),
        sa.Column("profile_path", sa.String(300), nullable=True),
    )
    op.create_index("ix_people_tmdb_id", "people", ["tmdb_id"], unique=True)
    op.create_table(
        "title_people",
        sa.Column("title_id", sa.Integer(), sa.ForeignKey("titles.id"), primary_key=True),
        sa.Column("person_id", sa.Integer(), sa.ForeignKey("people.id"), primary_key=True),
        sa.Column("role", ROLE_TYPE, primary_key=True),
        sa.Column("position", sa.Integer(), nullable=False),
        sa.Column("character", sa.String(300), nullable=True),
    )
    op.create_index("ix_title_people_person_id", "title_people", ["person_id"])
    # The cast is capped at 20 valid members (position counts valid rows only); the others are not.
    for source, cap in ((_CAST, "WHERE e.position < 20"), (_DIRECTORS, ""), (_CREATORS, "")):
        op.execute(
            source
            + f"""
            INSERT INTO people (tmdb_id, name, profile_path)
            SELECT DISTINCT ON (e.tmdb_id) e.tmdb_id, e.name, e.profile_path FROM entries AS e
            {cap}
            ON CONFLICT (tmdb_id) DO NOTHING
            """
        )
        op.execute(
            source
            + f"""
            INSERT INTO title_people (title_id, person_id, role, position, character)
            SELECT DISTINCT ON (e.title_id, p.id, e.role) e.title_id, p.id, e.role, e.position, e.character
            FROM entries AS e JOIN people AS p ON p.tmdb_id = e.tmdb_id
            {cap}
            ON CONFLICT DO NOTHING
            """
        )


def downgrade() -> None:
    op.drop_index("ix_title_people_person_id", table_name="title_people")
    op.drop_table("title_people")
    op.drop_index("ix_people_tmdb_id", table_name="people")
    op.drop_table("people")
    ROLE_TYPE.drop(op.get_bind(), checkfirst=True)
