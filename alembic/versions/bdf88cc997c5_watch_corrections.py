#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/01 09:27:45.868053
Revised: 2026/12/01 11:22:08.840071

watch corrections

Item 63: a watched episode counts its own runtime (episodes.runtime_minutes),
not the show's. users.total_watch_minutes keeps the base (every watched
episode at the show's runtime) and adds one correction per watched episode
that has its own runtime. The correction functions and the triggers that keep
them current are installed from frozen copies of the SQL, and every user's
total is recomputed once so the stored totals include the corrections.

Downgrade restores the previous recompute_user_watch_minutes, drops the
correction triggers and functions, and recomputes every total without them.

Revision ID: bdf88cc997c5
Revises: e3a7c5b2d9f4
Create Date: 2026-12-01 15:30:00.000000

"""

from collections.abc import Sequence

from alembic import op

# revision identifiers, used by Alembic.
revision: str = "bdf88cc997c5"
down_revision: str | Sequence[str] | None = "e3a7c5b2d9f4"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None

# Frozen copies of the SQL as this revision was written: never import them
# from renar_backend.db_triggers (see tests/test_migrations.py).
_WATCH_SQL = """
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
        ) + _item_corrections(mi.id, mi.title_id))
        FROM media_items mi
        JOIN titles t ON t.id = mi.title_id
        WHERE mi.user_id = target_user_id
    ), 0)
    WHERE id = target_user_id;
END;
$$ LANGUAGE plpgsql;

-- Item 63: a watched episode that has its own runtime counts that runtime, not
-- the show's. The correction is own runtime minus the show's effective runtime
-- (its runtime, else DEFAULT_EPISODE_RUNTIME); the base above still counts every
-- watched episode at the show's runtime, so the two add up to the right total.
-- Plain SQL, not plpgsql: the planner inlines it into the set-based triggers, so a
-- bulk mark pays no function call per row.
CREATE OR REPLACE FUNCTION _watch_correction(p_runtime integer, p_show_runtime integer)
RETURNS bigint AS $$
    SELECT CASE
        WHEN p_runtime IS NULL THEN 0
        ELSE p_runtime - COALESCE(p_show_runtime, 40)
    END::bigint;
$$ LANGUAGE sql IMMUTABLE;

-- The correction of one watched episode row of one library entry.
CREATE OR REPLACE FUNCTION _row_correction(p_item_id integer, p_season integer, p_episode integer)
RETURNS bigint AS $$
DECLARE
    result bigint;
BEGIN
    SELECT _watch_correction(e.runtime_minutes, t.runtime_minutes) INTO result
    FROM media_items mi
    JOIN titles t ON t.id = mi.title_id
    JOIN episodes e ON e.title_id = mi.title_id AND e.season = p_season AND e.episode_number = p_episode
    WHERE mi.id = p_item_id AND e.runtime_minutes IS NOT NULL;
    RETURN COALESCE(result, 0);
END;
$$ LANGUAGE plpgsql;

-- The corrections of every watched episode of one library entry, under the
-- given title (used when the entry moves between titles, and on delete).
CREATE OR REPLACE FUNCTION _item_corrections(p_item_id integer, p_title_id integer)
RETURNS bigint AS $$
DECLARE
    show_runtime integer;
    total bigint;
BEGIN
    SELECT runtime_minutes INTO show_runtime FROM titles WHERE id = p_title_id;
    SELECT COALESCE(SUM(_watch_correction(e.runtime_minutes, show_runtime)), 0) INTO total
    FROM episode_watches ew
    JOIN episodes e ON e.title_id = p_title_id AND e.season = ew.season AND e.episode_number = ew.episode
    WHERE ew.media_item_id = p_item_id AND e.runtime_minutes IS NOT NULL;
    RETURN total;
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

_CORRECTIONS_SQL = """
-- Statement-level, over transition tables: a bulk insert of watches updates each
-- user's total once, not once per row (a per-row trigger made a 500-episode bulk
-- about twenty times slower). The aggregate is the sum of each row's correction.
CREATE OR REPLACE FUNCTION trg_episode_watches_correction_insert() RETURNS trigger AS $$
BEGIN
    UPDATE users SET total_watch_minutes = users.total_watch_minutes + d.delta
    FROM (
        SELECT mi.user_id, SUM(_watch_correction(e.runtime_minutes, t.runtime_minutes)) AS delta
        FROM new_watches AS w
        JOIN media_items AS mi ON mi.id = w.media_item_id
        JOIN titles AS t ON t.id = mi.title_id
        JOIN episodes AS e ON e.title_id = mi.title_id AND e.season = w.season AND e.episode_number = w.episode
        WHERE e.runtime_minutes IS NOT NULL
        GROUP BY mi.user_id
    ) AS d
    WHERE users.id = d.user_id AND d.delta <> 0;
    RETURN NULL;
END;
$$ LANGUAGE plpgsql;

-- When the entry is itself being deleted, its own BEFORE DELETE trigger has already
-- taken these corrections off, and the media_items row is gone here: the join is empty.
CREATE OR REPLACE FUNCTION trg_episode_watches_correction_delete() RETURNS trigger AS $$
BEGIN
    UPDATE users SET total_watch_minutes = users.total_watch_minutes - d.delta
    FROM (
        SELECT mi.user_id, SUM(_watch_correction(e.runtime_minutes, t.runtime_minutes)) AS delta
        FROM old_watches AS w
        JOIN media_items AS mi ON mi.id = w.media_item_id
        JOIN titles AS t ON t.id = mi.title_id
        JOIN episodes AS e ON e.title_id = mi.title_id AND e.season = w.season AND e.episode_number = w.episode
        WHERE e.runtime_minutes IS NOT NULL
        GROUP BY mi.user_id
    ) AS d
    WHERE users.id = d.user_id AND d.delta <> 0;
    RETURN NULL;
END;
$$ LANGUAGE plpgsql;

-- A watch moved to another entry or episode: the old corrections come off their owner's
-- total and the new ones go on, per user, so a move between users is right too.
-- No column list here: PostgreSQL refuses transition tables with one. A statement that
-- changes neither the episode, the season nor the entry nets to zero per user.
CREATE OR REPLACE FUNCTION trg_episode_watches_correction_update() RETURNS trigger AS $$
BEGIN
    UPDATE users SET total_watch_minutes = users.total_watch_minutes + d.delta
    FROM (
        SELECT changes.user_id, SUM(changes.signed) AS delta
        FROM (
            SELECT mi.user_id, _watch_correction(e.runtime_minutes, t.runtime_minutes) AS signed
            FROM new_watches AS w
            JOIN media_items AS mi ON mi.id = w.media_item_id
            JOIN titles AS t ON t.id = mi.title_id
            JOIN episodes AS e ON e.title_id = mi.title_id AND e.season = w.season AND e.episode_number = w.episode
            WHERE e.runtime_minutes IS NOT NULL
            UNION ALL
            SELECT mi.user_id, -_watch_correction(e.runtime_minutes, t.runtime_minutes)
            FROM old_watches AS w
            JOIN media_items AS mi ON mi.id = w.media_item_id
            JOIN titles AS t ON t.id = mi.title_id
            JOIN episodes AS e ON e.title_id = mi.title_id AND e.season = w.season AND e.episode_number = w.episode
            WHERE e.runtime_minutes IS NOT NULL
        ) AS changes(user_id, signed)
        GROUP BY changes.user_id
    ) AS d
    WHERE users.id = d.user_id AND d.delta <> 0;
    RETURN NULL;
END;
$$ LANGUAGE plpgsql;

DROP TRIGGER IF EXISTS episode_watches_correction_iud ON episode_watches;
DROP TRIGGER IF EXISTS episode_watches_correction_insert ON episode_watches;
CREATE TRIGGER episode_watches_correction_insert
AFTER INSERT ON episode_watches
REFERENCING NEW TABLE AS new_watches
FOR EACH STATEMENT EXECUTE FUNCTION trg_episode_watches_correction_insert();

DROP TRIGGER IF EXISTS episode_watches_correction_delete ON episode_watches;
CREATE TRIGGER episode_watches_correction_delete
AFTER DELETE ON episode_watches
REFERENCING OLD TABLE AS old_watches
FOR EACH STATEMENT EXECUTE FUNCTION trg_episode_watches_correction_delete();

DROP TRIGGER IF EXISTS episode_watches_correction_update ON episode_watches;
CREATE TRIGGER episode_watches_correction_update
AFTER UPDATE ON episode_watches
REFERENCING OLD TABLE AS old_watches NEW TABLE AS new_watches
FOR EACH STATEMENT EXECUTE FUNCTION trg_episode_watches_correction_update();

-- an episode's runtime, number, season or title changed (or it was added or removed):
-- take off what the old episode contributed to the watches that counted it, add what
-- the new one does
CREATE OR REPLACE FUNCTION trg_episodes_correction() RETURNS trigger AS $$
BEGIN
    IF TG_OP IN ('UPDATE', 'DELETE') AND OLD.runtime_minutes IS NOT NULL THEN
        UPDATE users u SET total_watch_minutes = u.total_watch_minutes - d.delta
        FROM (
            SELECT mi.user_id, SUM(_watch_correction(OLD.runtime_minutes, t.runtime_minutes)) AS delta
            FROM episode_watches ew
            JOIN media_items mi ON mi.id = ew.media_item_id
            JOIN titles t ON t.id = mi.title_id
            WHERE mi.title_id = OLD.title_id AND ew.season = OLD.season AND ew.episode = OLD.episode_number
            GROUP BY mi.user_id
        ) AS d
        WHERE u.id = d.user_id AND d.delta <> 0;
    END IF;
    IF TG_OP IN ('UPDATE', 'INSERT') AND NEW.runtime_minutes IS NOT NULL THEN
        UPDATE users u SET total_watch_minutes = u.total_watch_minutes + d.delta
        FROM (
            SELECT mi.user_id, SUM(_watch_correction(NEW.runtime_minutes, t.runtime_minutes)) AS delta
            FROM episode_watches ew
            JOIN media_items mi ON mi.id = ew.media_item_id
            JOIN titles t ON t.id = mi.title_id
            WHERE mi.title_id = NEW.title_id AND ew.season = NEW.season AND ew.episode = NEW.episode_number
            GROUP BY mi.user_id
        ) AS d
        WHERE u.id = d.user_id AND d.delta <> 0;
    END IF;
    RETURN COALESCE(NEW, OLD);
END;
$$ LANGUAGE plpgsql;

DROP TRIGGER IF EXISTS episodes_correction_iud ON episodes;
CREATE TRIGGER episodes_correction_iud
AFTER INSERT OR DELETE ON episodes
FOR EACH ROW EXECUTE FUNCTION trg_episodes_correction();

DROP TRIGGER IF EXISTS episodes_correction_update ON episodes;
CREATE TRIGGER episodes_correction_update
AFTER UPDATE OF runtime_minutes, season, episode_number, title_id ON episodes
FOR EACH ROW
WHEN (OLD.runtime_minutes IS DISTINCT FROM NEW.runtime_minutes OR OLD.season IS DISTINCT FROM NEW.season
      OR OLD.episode_number IS DISTINCT FROM NEW.episode_number OR OLD.title_id IS DISTINCT FROM NEW.title_id)
EXECUTE FUNCTION trg_episodes_correction();

-- the show's runtime moves the base of every watched episode (trg_titles_watch_minutes),
-- so the watched episodes that have their own runtime take the change back off
CREATE OR REPLACE FUNCTION trg_titles_correction() RETURNS trigger AS $$
DECLARE
    old_r integer := COALESCE(OLD.runtime_minutes, 40);
    new_r integer := COALESCE(NEW.runtime_minutes, 40);
BEGIN
    IF old_r <> new_r THEN
        UPDATE users u SET total_watch_minutes = u.total_watch_minutes - (new_r - old_r) * d.n
        FROM (
            SELECT mi.user_id, COUNT(*) AS n
            FROM episode_watches ew
            JOIN media_items mi ON mi.id = ew.media_item_id
            JOIN episodes e ON e.title_id = mi.title_id AND e.season = ew.season AND e.episode_number = ew.episode
            WHERE mi.title_id = NEW.id AND e.runtime_minutes IS NOT NULL
            GROUP BY mi.user_id
        ) AS d
        WHERE u.id = d.user_id;
    END IF;
    RETURN NEW;
END;
$$ LANGUAGE plpgsql;

DROP TRIGGER IF EXISTS titles_correction_update ON titles;
CREATE TRIGGER titles_correction_update
AFTER UPDATE OF runtime_minutes ON titles
FOR EACH ROW
WHEN (OLD.runtime_minutes IS DISTINCT FROM NEW.runtime_minutes)
EXECUTE FUNCTION trg_titles_correction();

-- an entry deleted with its rows (directly, or by a cascade): its corrections come off
-- here, while its episode rows still exist; the rows' own triggers do nothing then
CREATE OR REPLACE FUNCTION trg_media_items_correction_delete() RETURNS trigger AS $$
DECLARE
    d bigint;
BEGIN
    d := _item_corrections(OLD.id, OLD.title_id);
    IF d <> 0 THEN
        UPDATE users SET total_watch_minutes = total_watch_minutes - d WHERE id = OLD.user_id;
    END IF;
    RETURN OLD;
END;
$$ LANGUAGE plpgsql;

DROP TRIGGER IF EXISTS media_items_correction_delete ON media_items;
CREATE TRIGGER media_items_correction_delete
BEFORE DELETE ON media_items
FOR EACH ROW EXECUTE FUNCTION trg_media_items_correction_delete();

-- an entry moved to another title (a relink or a title merge): its watched episodes
-- now count under the new title's episodes and runtime
CREATE OR REPLACE FUNCTION trg_media_items_correction_relink() RETURNS trigger AS $$
DECLARE
    d bigint;
BEGIN
    d := _item_corrections(NEW.id, NEW.title_id) - _item_corrections(OLD.id, OLD.title_id);
    IF d <> 0 THEN
        UPDATE users SET total_watch_minutes = total_watch_minutes + d WHERE id = NEW.user_id;
    END IF;
    RETURN NEW;
END;
$$ LANGUAGE plpgsql;

DROP TRIGGER IF EXISTS media_items_correction_relink ON media_items;
CREATE TRIGGER media_items_correction_relink
AFTER UPDATE OF title_id ON media_items
FOR EACH ROW
WHEN (OLD.title_id IS DISTINCT FROM NEW.title_id)
EXECUTE FUNCTION trg_media_items_correction_relink();
"""

_PREVIOUS_RECOMPUTE_SQL = """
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
"""

_RECOMPUTE_ALL = "SELECT recompute_user_watch_minutes(id) FROM users"

_DROP_CORRECTIONS = """
DROP TRIGGER IF EXISTS episode_watches_correction_update ON episode_watches;
DROP TRIGGER IF EXISTS episode_watches_correction_delete ON episode_watches;
DROP TRIGGER IF EXISTS episode_watches_correction_insert ON episode_watches;
DROP TRIGGER IF EXISTS episodes_correction_update ON episodes;
DROP TRIGGER IF EXISTS episodes_correction_iud ON episodes;
DROP TRIGGER IF EXISTS titles_correction_update ON titles;
DROP TRIGGER IF EXISTS media_items_correction_delete ON media_items;
DROP TRIGGER IF EXISTS media_items_correction_relink ON media_items;
DROP FUNCTION IF EXISTS trg_episode_watches_correction_update();
DROP FUNCTION IF EXISTS trg_episode_watches_correction_delete();
DROP FUNCTION IF EXISTS trg_episode_watches_correction_insert();
DROP FUNCTION IF EXISTS trg_episodes_correction();
DROP FUNCTION IF EXISTS trg_titles_correction();
DROP FUNCTION IF EXISTS trg_media_items_correction_delete();
DROP FUNCTION IF EXISTS trg_media_items_correction_relink();
DROP FUNCTION IF EXISTS _item_corrections(integer, integer);
DROP FUNCTION IF EXISTS _row_correction(integer, integer, integer);
DROP FUNCTION IF EXISTS _watch_correction(integer, integer);
"""


def upgrade() -> None:
    op.execute(_WATCH_SQL)
    op.execute(_CORRECTIONS_SQL)
    op.execute(_RECOMPUTE_ALL)


def downgrade() -> None:
    op.execute(_PREVIOUS_RECOMPUTE_SQL)
    op.execute(_DROP_CORRECTIONS)
    op.execute(_RECOMPUTE_ALL)
