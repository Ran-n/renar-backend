#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/29 15:38:30.798112
Revised: 2026/12/01 10:28:37.854468

endpoint stats: NULLS NOT DISTINCT; comment scope checks

Two rules the models always described, now enforced by the database.

endpoint_stats: anonymous calls keep user_id NULL, and a plain UNIQUE treats
NULLs as distinct, so two racing first requests for the same route could each
insert an anonymous row and the counts split. The key becomes UNIQUE NULLS NOT
DISTINCT. Rows already split are merged first (counts added, latest time kept).

comments: a root comment (no parent) belongs to a title; a reply belongs to no
title and has no season or episode, its scope being its root's. Replies that
stored a copy of that scope are cleared first. A root with no title can't be
repaired from the row itself, so the upgrade stops, changing nothing, until
that row is given a title or deleted.

Downgrade drops the checks and restores the plain unique key. The merged
counts and cleared scopes stay.

Revision ID: 46cd91af5c18
Revises: e8a69e2d19d3
Create Date: 2026-11-29 00:00:00.000000

"""

from collections.abc import Sequence

from alembic import op

# revision identifiers, used by Alembic.
revision: str = "46cd91af5c18"
down_revision: str | Sequence[str] | None = "e8a69e2d19d3"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None

_LOCKS = "LOCK TABLE endpoint_stats, comments IN ACCESS EXCLUSIVE MODE;"
_MERGE_ANONYMOUS_STATS = """
UPDATE endpoint_stats AS keep
SET count = merged.total, last_at = merged.latest
FROM (
    SELECT MIN(id) AS keep_id, SUM(count) AS total, MAX(last_at) AS latest
    FROM endpoint_stats
    WHERE user_id IS NULL
    GROUP BY method, path
    HAVING COUNT(*) > 1
) AS merged
WHERE keep.id = merged.keep_id;
DELETE FROM endpoint_stats AS dup
USING endpoint_stats AS keep
WHERE dup.user_id IS NULL AND keep.user_id IS NULL
  AND dup.method = keep.method AND dup.path = keep.path AND dup.id > keep.id;
"""
_STRANDED_ROOTS = """
DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM comments WHERE parent_id IS NULL AND title_id IS NULL) THEN
        RAISE EXCEPTION 'root comments with no title: give them a title or delete them, then upgrade again';
    END IF;
END $$
"""
_CLEAR_REPLY_SCOPE = """
UPDATE comments SET title_id = NULL, season = NULL, episode = NULL
WHERE parent_id IS NOT NULL AND (title_id IS NOT NULL OR season IS NOT NULL OR episode IS NOT NULL)
"""

_LOCK_TIMEOUT = "300ms"
_LOCK_ATTEMPTS = 100


def _lock(statement: str) -> None:
    """Take every lock the migration needs or none, retrying while a request
    holds one (a plpgsql exception block is a savepoint: leaving it by an
    error releases the locks it took). Gives up with nothing changed."""
    op.execute(f"SET LOCAL lock_timeout = '{_LOCK_TIMEOUT}'")
    op.execute(f"""
        DO $$
        BEGIN
            FOR attempt IN 1..{_LOCK_ATTEMPTS} LOOP
                BEGIN
                    {statement}
                    RETURN;
                EXCEPTION WHEN lock_not_available THEN
                    PERFORM pg_sleep(0.3);
                END;
            END LOOP;
            RAISE EXCEPTION 'the tables stayed busy, nothing was changed' USING ERRCODE = 'lock_not_available';
        END $$
    """)
    op.execute("SET LOCAL lock_timeout TO DEFAULT")


def upgrade() -> None:
    """Upgrade schema."""
    _lock(_LOCKS)
    op.execute(_MERGE_ANONYMOUS_STATS)
    op.execute("ALTER TABLE endpoint_stats DROP CONSTRAINT uq_endpoint_stat")
    op.execute(
        "ALTER TABLE endpoint_stats ADD CONSTRAINT uq_endpoint_stat UNIQUE NULLS NOT DISTINCT (method, path, user_id)"
    )
    op.execute(_STRANDED_ROOTS)
    op.execute(_CLEAR_REPLY_SCOPE)
    op.execute(
        "ALTER TABLE comments ADD CONSTRAINT ck_comments_root_has_title "
        "CHECK (parent_id IS NOT NULL OR title_id IS NOT NULL)"
    )
    op.execute(
        "ALTER TABLE comments ADD CONSTRAINT ck_comments_reply_unscoped "
        "CHECK (parent_id IS NULL OR (title_id IS NULL AND season IS NULL AND episode IS NULL))"
    )


def downgrade() -> None:
    """Downgrade schema."""
    _lock(_LOCKS)
    op.execute("ALTER TABLE comments DROP CONSTRAINT ck_comments_reply_unscoped")
    op.execute("ALTER TABLE comments DROP CONSTRAINT ck_comments_root_has_title")
    op.execute("ALTER TABLE endpoint_stats DROP CONSTRAINT uq_endpoint_stat")
    op.execute("ALTER TABLE endpoint_stats ADD CONSTRAINT uq_endpoint_stat UNIQUE (method, path, user_id)")
