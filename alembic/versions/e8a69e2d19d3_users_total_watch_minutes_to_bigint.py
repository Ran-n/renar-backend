#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/29 15:37:32.628614
Revised: 2026/12/01 10:28:39.088891

users.total_watch_minutes becomes BIGINT

A user's watch minutes are a sum over the whole library, and a large
library's total can pass the INTEGER range (2**31 minutes, about 4,000
years). The column and the trigger arithmetic that keeps it current both
used integer, so the sum could overflow. Both move to bigint.

The contribution function changes its return type, which CREATE OR REPLACE
can't do, so it is dropped first. The watch-minutes triggers and functions
are then installed from the frozen copy of the SQL, the way db_triggers.py
installs them.

Downgrade refuses, before anything changes, while any total is above the
INTEGER range.

Revision ID: e8a69e2d19d3
Revises: e9b27d5a1c48
Create Date: 2026-11-29 00:00:00.000000

"""

from collections.abc import Sequence

from alembic import op

# revision identifiers, used by Alembic.
revision: str = "e8a69e2d19d3"
down_revision: str | Sequence[str] | None = "e9b27d5a1c48"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None

# Frozen copies of the watch-minutes SQL, new and previous: never import them
# from renar_backend.db_triggers (see tests/test_migrations.py).
_NEW_WATCH_SQL = """
-- One row's watch-minutes contribution: film → runtime if completed; tv show
-- → episodes_watched (or total_episodes, if completed with no per-episode
-- count) times runtime. Single source of truth for the aggregate CASE logic,
-- used both by the incremental triggers below and by the manual full-resync
-- utility (recompute_user_watch_minutes).
CREATE OR REPLACE FUNCTION _watch_minutes_contribution(
    p_status text, p_episodes_watched integer, p_media_type text,
    p_runtime_minutes integer, p_total_episodes integer
) RETURNS bigint AS $$
DECLARE
    eps bigint;
BEGIN
    IF p_media_type = 'film' THEN
        IF p_status = 'completed' THEN
            RETURN COALESCE(p_runtime_minutes, 110);
        END IF;
        RETURN 0;
    ELSIF p_media_type = 'tv_show' THEN
        eps := p_episodes_watched;
        IF p_status = 'completed' AND p_episodes_watched = 0 AND p_total_episodes IS NOT NULL THEN
            eps := p_total_episodes;
        END IF;
        RETURN eps * COALESCE(p_runtime_minutes, 40);
    END IF;
    RETURN 0;
END;
$$ LANGUAGE plpgsql IMMUTABLE;

-- Manual repair utility only — NOT on the trigger hot path. The triggers
-- below maintain total_watch_minutes incrementally; this recomputes one
-- user's total from scratch, for ad-hoc resync if the column is ever
-- suspected to have drifted (e.g. a manual data fix that bypassed triggers).
CREATE OR REPLACE FUNCTION recompute_user_watch_minutes(target_user_id integer)
RETURNS void AS $$
BEGIN
    UPDATE users
    SET total_watch_minutes = COALESCE((
        SELECT SUM(_watch_minutes_contribution(
            mi.status::text, mi.episodes_watched, t.media_type::text, t.runtime_minutes, t.total_episodes
        ))
        FROM media_items mi
        JOIN titles t ON t.id = mi.title_id
        WHERE mi.user_id = target_user_id
    ), 0)
    WHERE id = target_user_id;
END;
$$ LANGUAGE plpgsql;

-- Incremental: computes the old/new contribution from OLD/NEW and their
-- titles, and applies just the difference — O(1), not a scan of the user's
-- library.
CREATE OR REPLACE FUNCTION trg_media_items_watch_minutes() RETURNS trigger AS $$
DECLARE
    old_title record;
    new_title record;
    old_contribution bigint := 0;
    new_contribution bigint := 0;
BEGIN
    -- each side uses its own title: a relink or a title merge moves the row
    -- to a title with a different runtime
    IF TG_OP IN ('UPDATE', 'DELETE') THEN
        SELECT media_type, runtime_minutes, total_episodes INTO old_title FROM titles WHERE id = OLD.title_id;
        old_contribution := _watch_minutes_contribution(
            OLD.status::text, OLD.episodes_watched, old_title.media_type::text,
            old_title.runtime_minutes, old_title.total_episodes
        );
    END IF;
    IF TG_OP IN ('UPDATE', 'INSERT') THEN
        SELECT media_type, runtime_minutes, total_episodes INTO new_title FROM titles WHERE id = NEW.title_id;
        new_contribution := _watch_minutes_contribution(
            NEW.status::text, NEW.episodes_watched, new_title.media_type::text,
            new_title.runtime_minutes, new_title.total_episodes
        );
    END IF;

    IF TG_OP = 'DELETE' THEN
        UPDATE users SET total_watch_minutes = total_watch_minutes - old_contribution WHERE id = OLD.user_id;
        RETURN OLD;
    ELSIF TG_OP = 'INSERT' THEN
        UPDATE users SET total_watch_minutes = total_watch_minutes + new_contribution WHERE id = NEW.user_id;
        RETURN NEW;
    ELSE
        IF OLD.user_id IS DISTINCT FROM NEW.user_id THEN
            UPDATE users SET total_watch_minutes = total_watch_minutes - old_contribution WHERE id = OLD.user_id;
            UPDATE users SET total_watch_minutes = total_watch_minutes + new_contribution WHERE id = NEW.user_id;
        ELSIF old_contribution IS DISTINCT FROM new_contribution THEN
            UPDATE users SET total_watch_minutes = total_watch_minutes + (new_contribution - old_contribution)
            WHERE id = NEW.user_id;
        END IF;
        RETURN NEW;
    END IF;
END;
$$ LANGUAGE plpgsql;

DROP TRIGGER IF EXISTS media_items_watch_minutes_iud ON media_items;
CREATE TRIGGER media_items_watch_minutes_iud
AFTER INSERT OR DELETE ON media_items
FOR EACH ROW EXECUTE FUNCTION trg_media_items_watch_minutes();

DROP TRIGGER IF EXISTS media_items_watch_minutes_update ON media_items;
CREATE TRIGGER media_items_watch_minutes_update
AFTER UPDATE ON media_items
FOR EACH ROW
WHEN (
    OLD.status IS DISTINCT FROM NEW.status
    OR OLD.episodes_watched IS DISTINCT FROM NEW.episodes_watched
    OR OLD.user_id IS DISTINCT FROM NEW.user_id
    OR OLD.title_id IS DISTINCT FROM NEW.title_id
)
EXECUTE FUNCTION trg_media_items_watch_minutes();

-- titles: runtime_minutes/total_episodes are shared facts a TMDB refresh can
-- change underneath every user who has that title in their library — this
-- fans out to each of them, but each is still an O(1) delta (uq_user_title
-- means at most one media_items row per (user, title)), not a full recompute
-- of that user's whole library.
-- Set-based, not a per-row PL/pgSQL loop with N individual UPDATE
-- statements: one UPDATE...FROM applies every affected user's delta in a
-- single execution, however many users share this title.
CREATE OR REPLACE FUNCTION trg_titles_watch_minutes() RETURNS trigger AS $$
BEGIN
    UPDATE users
    SET total_watch_minutes = total_watch_minutes + d.delta
    FROM (
        SELECT
            mi.user_id,
            _watch_minutes_contribution(
                mi.status::text, mi.episodes_watched, NEW.media_type::text, NEW.runtime_minutes, NEW.total_episodes
            )
            - _watch_minutes_contribution(
                mi.status::text, mi.episodes_watched, OLD.media_type::text, OLD.runtime_minutes, OLD.total_episodes
            ) AS delta
        FROM media_items mi
        WHERE mi.title_id = NEW.id
    ) AS d
    WHERE users.id = d.user_id AND d.delta != 0;
    RETURN NEW;
END;
$$ LANGUAGE plpgsql;

DROP TRIGGER IF EXISTS titles_watch_minutes_update ON titles;
CREATE TRIGGER titles_watch_minutes_update
AFTER UPDATE ON titles
FOR EACH ROW
WHEN (
    OLD.runtime_minutes IS DISTINCT FROM NEW.runtime_minutes
    OR OLD.total_episodes IS DISTINCT FROM NEW.total_episodes
)
EXECUTE FUNCTION trg_titles_watch_minutes();
"""
_OLD_WATCH_SQL = """
-- One row's watch-minutes contribution: film → runtime if completed; tv show
-- → episodes_watched (or total_episodes, if completed with no per-episode
-- count) times runtime. Single source of truth for the aggregate CASE logic,
-- used both by the incremental triggers below and by the manual full-resync
-- utility (recompute_user_watch_minutes).
CREATE OR REPLACE FUNCTION _watch_minutes_contribution(
    p_status text, p_episodes_watched integer, p_media_type text,
    p_runtime_minutes integer, p_total_episodes integer
) RETURNS integer AS $$
DECLARE
    eps integer;
BEGIN
    IF p_media_type = 'film' THEN
        IF p_status = 'completed' THEN
            RETURN COALESCE(p_runtime_minutes, 110);
        END IF;
        RETURN 0;
    ELSIF p_media_type = 'tv_show' THEN
        eps := p_episodes_watched;
        IF p_status = 'completed' AND p_episodes_watched = 0 AND p_total_episodes IS NOT NULL THEN
            eps := p_total_episodes;
        END IF;
        RETURN eps * COALESCE(p_runtime_minutes, 40);
    END IF;
    RETURN 0;
END;
$$ LANGUAGE plpgsql IMMUTABLE;

-- Manual repair utility only — NOT on the trigger hot path. The triggers
-- below maintain total_watch_minutes incrementally; this recomputes one
-- user's total from scratch, for ad-hoc resync if the column is ever
-- suspected to have drifted (e.g. a manual data fix that bypassed triggers).
CREATE OR REPLACE FUNCTION recompute_user_watch_minutes(target_user_id integer)
RETURNS void AS $$
BEGIN
    UPDATE users
    SET total_watch_minutes = COALESCE((
        SELECT SUM(_watch_minutes_contribution(
            mi.status::text, mi.episodes_watched, t.media_type::text, t.runtime_minutes, t.total_episodes
        ))
        FROM media_items mi
        JOIN titles t ON t.id = mi.title_id
        WHERE mi.user_id = target_user_id
    ), 0)
    WHERE id = target_user_id;
END;
$$ LANGUAGE plpgsql;

-- Incremental: computes the old/new contribution from OLD/NEW and their
-- titles, and applies just the difference — O(1), not a scan of the user's
-- library.
CREATE OR REPLACE FUNCTION trg_media_items_watch_minutes() RETURNS trigger AS $$
DECLARE
    old_title record;
    new_title record;
    old_contribution integer := 0;
    new_contribution integer := 0;
BEGIN
    -- each side uses its own title: a relink or a title merge moves the row
    -- to a title with a different runtime
    IF TG_OP IN ('UPDATE', 'DELETE') THEN
        SELECT media_type, runtime_minutes, total_episodes INTO old_title FROM titles WHERE id = OLD.title_id;
        old_contribution := _watch_minutes_contribution(
            OLD.status::text, OLD.episodes_watched, old_title.media_type::text,
            old_title.runtime_minutes, old_title.total_episodes
        );
    END IF;
    IF TG_OP IN ('UPDATE', 'INSERT') THEN
        SELECT media_type, runtime_minutes, total_episodes INTO new_title FROM titles WHERE id = NEW.title_id;
        new_contribution := _watch_minutes_contribution(
            NEW.status::text, NEW.episodes_watched, new_title.media_type::text,
            new_title.runtime_minutes, new_title.total_episodes
        );
    END IF;

    IF TG_OP = 'DELETE' THEN
        UPDATE users SET total_watch_minutes = total_watch_minutes - old_contribution WHERE id = OLD.user_id;
        RETURN OLD;
    ELSIF TG_OP = 'INSERT' THEN
        UPDATE users SET total_watch_minutes = total_watch_minutes + new_contribution WHERE id = NEW.user_id;
        RETURN NEW;
    ELSE
        IF OLD.user_id IS DISTINCT FROM NEW.user_id THEN
            UPDATE users SET total_watch_minutes = total_watch_minutes - old_contribution WHERE id = OLD.user_id;
            UPDATE users SET total_watch_minutes = total_watch_minutes + new_contribution WHERE id = NEW.user_id;
        ELSIF old_contribution IS DISTINCT FROM new_contribution THEN
            UPDATE users SET total_watch_minutes = total_watch_minutes + (new_contribution - old_contribution)
            WHERE id = NEW.user_id;
        END IF;
        RETURN NEW;
    END IF;
END;
$$ LANGUAGE plpgsql;

DROP TRIGGER IF EXISTS media_items_watch_minutes_iud ON media_items;
CREATE TRIGGER media_items_watch_minutes_iud
AFTER INSERT OR DELETE ON media_items
FOR EACH ROW EXECUTE FUNCTION trg_media_items_watch_minutes();

DROP TRIGGER IF EXISTS media_items_watch_minutes_update ON media_items;
CREATE TRIGGER media_items_watch_minutes_update
AFTER UPDATE ON media_items
FOR EACH ROW
WHEN (
    OLD.status IS DISTINCT FROM NEW.status
    OR OLD.episodes_watched IS DISTINCT FROM NEW.episodes_watched
    OR OLD.user_id IS DISTINCT FROM NEW.user_id
    OR OLD.title_id IS DISTINCT FROM NEW.title_id
)
EXECUTE FUNCTION trg_media_items_watch_minutes();

-- titles: runtime_minutes/total_episodes are shared facts a TMDB refresh can
-- change underneath every user who has that title in their library — this
-- fans out to each of them, but each is still an O(1) delta (uq_user_title
-- means at most one media_items row per (user, title)), not a full recompute
-- of that user's whole library.
-- Set-based, not a per-row PL/pgSQL loop with N individual UPDATE
-- statements: one UPDATE...FROM applies every affected user's delta in a
-- single execution, however many users share this title.
CREATE OR REPLACE FUNCTION trg_titles_watch_minutes() RETURNS trigger AS $$
BEGIN
    UPDATE users
    SET total_watch_minutes = total_watch_minutes + d.delta
    FROM (
        SELECT
            mi.user_id,
            _watch_minutes_contribution(
                mi.status::text, mi.episodes_watched, NEW.media_type::text, NEW.runtime_minutes, NEW.total_episodes
            )
            - _watch_minutes_contribution(
                mi.status::text, mi.episodes_watched, OLD.media_type::text, OLD.runtime_minutes, OLD.total_episodes
            ) AS delta
        FROM media_items mi
        WHERE mi.title_id = NEW.id
    ) AS d
    WHERE users.id = d.user_id AND d.delta != 0;
    RETURN NEW;
END;
$$ LANGUAGE plpgsql;

DROP TRIGGER IF EXISTS titles_watch_minutes_update ON titles;
CREATE TRIGGER titles_watch_minutes_update
AFTER UPDATE ON titles
FOR EACH ROW
WHEN (
    OLD.runtime_minutes IS DISTINCT FROM NEW.runtime_minutes
    OR OLD.total_episodes IS DISTINCT FROM NEW.total_episodes
)
EXECUTE FUNCTION trg_titles_watch_minutes();
"""

_CONTRIBUTION = "DROP FUNCTION IF EXISTS _watch_minutes_contribution(text, integer, text, integer, integer);"
_LOCKS = "LOCK TABLE users, media_items, titles IN ACCESS EXCLUSIVE MODE;"
_FITS_INTEGER = """
DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM users WHERE total_watch_minutes > 2147483647) THEN
        RAISE EXCEPTION 'users.total_watch_minutes is above the INTEGER range; nothing was changed';
    END IF;
END $$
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
    op.execute(_CONTRIBUTION)
    op.execute("ALTER TABLE users ALTER COLUMN total_watch_minutes TYPE bigint")
    op.execute(_NEW_WATCH_SQL)


def downgrade() -> None:
    """Downgrade schema."""
    _lock(_LOCKS)
    op.execute(_FITS_INTEGER)
    op.execute(_CONTRIBUTION)
    op.execute("ALTER TABLE users ALTER COLUMN total_watch_minutes TYPE integer")
    op.execute(_OLD_WATCH_SQL)
