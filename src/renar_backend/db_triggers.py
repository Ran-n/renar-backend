#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/07/16 09:54:55.646441
Revised: 2026/12/09 01:56:03.413993

Postgres functions/triggers that keep denormalized aggregate columns in sync
at the database level — see docs/design-decisions.md, "users.total_watch_minutes:
a stored aggregate, maintained by a database trigger, not application code",
and its app_counters.total_users counterpart.

This module holds TODAY's trigger SQL. models.py registers it against each
relevant table's own "after_create" event, which makes it exist in the
schema Base.metadata.create_all() builds (tests/conftest.py).

Alembic migrations must NOT import it: each migration carries a frozen copy
of the SQL as it stood when it was written, so the history can be replayed
on an empty database. Changing any SQL here therefore needs a new migration
that applies the new version; tests/test_migrations.py fails when the two
routes (create_all and `alembic upgrade head`) end in different functions
or triggers.

The triggers maintain their columns incrementally (O(1) per row change),
not by re-aggregating on every write. OLD/NEW give the trigger exactly the
before/after values it needs to compute a delta, so this doesn't carry the
same risk as an app-level delta would: the two states are guaranteed
consistent by Postgres itself, in one place, not hand-computed at scattered
call sites.
"""

# File-size reason: today's trigger SQL kept in one place; splitting it is tracked as B29.

from .constants import DEFAULT_EPISODE_RUNTIME as _DEFAULT_EPISODE_RUNTIME
from .constants import DEFAULT_FILM_RUNTIME as _DEFAULT_FILM_RUNTIME

# CREATE OR REPLACE (functions) / DROP IF EXISTS + CREATE (triggers, no
# CREATE OR REPLACE TRIGGER before PG14) makes this safe to re-run — needed
# since Base.metadata.create_all() runs it again on every test's fresh schema.
WATCH_MINUTES_TRIGGER_SQL = f"""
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
            RETURN COALESCE(p_runtime_minutes, {_DEFAULT_FILM_RUNTIME});
        END IF;
        RETURN 0;
    ELSIF p_media_type = 'tv_show' THEN
        eps := p_episodes_watched;
        IF p_status = 'completed' AND p_episodes_watched = 0 AND p_total_episodes IS NOT NULL THEN
            eps := p_total_episodes;
        END IF;
        RETURN eps * COALESCE(p_runtime_minutes, {_DEFAULT_EPISODE_RUNTIME});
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
        ELSE p_runtime - COALESCE(p_show_runtime, {_DEFAULT_EPISODE_RUNTIME})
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

# Item 63: the corrections above kept current by triggers, one delta per change,
# each computed from the state at its own change (so changes made in one
# transaction add up). Attached to episode_watches in models.py: the triggers
# here touch episodes, titles and media_items as well.
WATCH_CORRECTIONS_TRIGGER_SQL = f"""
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
    old_r integer := COALESCE(OLD.runtime_minutes, {_DEFAULT_EPISODE_RUNTIME});
    new_r integer := COALESCE(NEW.runtime_minutes, {_DEFAULT_EPISODE_RUNTIME});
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

# app_counters.total_users backs /stats/ranking's percentile denominator
# (routers/stats.py._compute_ranking) and counts CONFIRMED, NOT BANNED users
# only (users.email_confirmed, users.banned; migration 2b8d5f0c7e13) — an
# unconfirmed/throwaway or banned account must not pad the
# denominator or the "ahead of me" comparison, closing the ranking-inflation
# gap a captcha alone doesn't (bulk hand-registered accounts still pass a
# captcha). COUNT(*) FROM users WHERE email_confirmed has no O(1) shortcut in
# Postgres — MVCC means every row's visibility must be checked, index or not
# — so at large user counts, computing it fresh on every ranking request
# becomes real, unavoidable latency. This keeps a running total instead,
# updated by the same one-row-at-a-time trigger pattern as
# total_watch_minutes: correct by construction, not by an app-level
# increment call that could be missed on some future write path.
#
# Two triggers, not one: INSERT/DELETE (trg_users_count) only ever sees a
# confirmed row on DELETE (a brand-new user is always email_confirmed=false),
# so a second trigger (trg_users_counted) watches the UPDATE that confirms,
# unconfirms, bans or unbans, in either direction.
#
# The (id=1) row is seeded here rather than assumed present, so this stays
# safe to run against a database that hasn't been through the seeding
# migration yet (e.g. Base.metadata.create_all() in tests, which has no
# concept of migration order).
USER_COUNT_TRIGGER_SQL = """
CREATE OR REPLACE FUNCTION trg_users_count() RETURNS trigger AS $$
BEGIN
    IF TG_OP = 'INSERT' THEN
        IF NEW.email_confirmed AND NOT NEW.banned THEN
            UPDATE app_counters SET total_users = total_users + 1 WHERE id = 1;
        END IF;
        RETURN NEW;
    ELSIF TG_OP = 'DELETE' THEN
        IF OLD.email_confirmed AND NOT OLD.banned THEN
            UPDATE app_counters SET total_users = total_users - 1 WHERE id = 1;
        END IF;
        RETURN OLD;
    END IF;
    RETURN NULL;
END;
$$ LANGUAGE plpgsql;

CREATE OR REPLACE FUNCTION trg_users_counted() RETURNS trigger AS $$
DECLARE
    was BOOLEAN := OLD.email_confirmed AND NOT OLD.banned;
    now_counted BOOLEAN := NEW.email_confirmed AND NOT NEW.banned;
BEGIN
    IF now_counted AND NOT was THEN
        UPDATE app_counters SET total_users = total_users + 1 WHERE id = 1;
    ELSIF was AND NOT now_counted THEN
        UPDATE app_counters SET total_users = total_users - 1 WHERE id = 1;
    END IF;
    RETURN NEW;
END;
$$ LANGUAGE plpgsql;

INSERT INTO app_counters (id, total_users)
VALUES (1, (SELECT COUNT(*) FROM users WHERE email_confirmed AND NOT banned))
ON CONFLICT (id) DO NOTHING;

DROP TRIGGER IF EXISTS users_count_iud ON users;
CREATE TRIGGER users_count_iud
AFTER INSERT OR DELETE ON users
FOR EACH ROW EXECUTE FUNCTION trg_users_count();

DROP TRIGGER IF EXISTS users_counted_update ON users;
CREATE TRIGGER users_counted_update
AFTER UPDATE ON users
FOR EACH ROW
WHEN (OLD.email_confirmed IS DISTINCT FROM NEW.email_confirmed OR OLD.banned IS DISTINCT FROM NEW.banned)
EXECUTE FUNCTION trg_users_counted();
"""

# titles.rating_sum/rating_count and episode_rating_aggregates back
# /media/ratings, /media/ratings/batch and /media/episode-ratings — each was
# previously a live query over every matching media_items/episode_watches
# row (title_ratings even pulled every individual rating value into Python
# just to sum() them there). Fine at today's scale, but that cost scales
# with "how many people rated this exact title/episode", which is precisely
# the number that grows fastest for a popular title — and worse, it's
# recomputed on every single read, so read traffic on a hot title
# multiplies the cost further. Same fix, same reasoning, as
# total_watch_minutes/total_users above: a running total maintained by an
# O(1)-per-row trigger, so a read is a single indexed point lookup
# regardless of how many ratings feed it.
#
# episode_rating_aggregates has no natural link from episode_watches (which
# only carries media_item_id, season, episode — not title_id), so the
# trigger resolves title_id via one extra lookup into media_items and
# upserts the aggregate row (ON CONFLICT DO UPDATE) — it may not exist yet
# on a title's very first episode rating, unlike titles.rating_sum/count
# which always has a row to update since a media_items row can't exist
# without its title already existing.
RATING_AGGREGATES_TRIGGER_SQL = """
-- A banned owner's ratings count nowhere: they are left out of every total here,
-- and a ban or an unban moves the user's contributions out or back in the same
-- transaction (trg_users_ratings_banned). The owner row is locked FOR NO KEY
-- UPDATE: a ban's UPDATE of that row waits for a rating write in flight, and a
-- rating write waits for a ban in flight, so the two can't interleave. Not FOR
-- SHARE: a media_items insert fires this trigger before the watch-minutes one,
-- which updates the same users row, and two such inserts holding a shared lock
-- would each wait for the other to upgrade it (a deadlock). A missing owner (its
-- row already deleted, so its ratings are being removed) counts as not banned,
-- and its contribution is still taken off.
CREATE OR REPLACE FUNCTION _rating_owner_counts(p_user_id integer) RETURNS boolean AS $$
    SELECT NOT COALESCE((SELECT banned FROM users WHERE id = p_user_id FOR NO KEY UPDATE), false);
$$ LANGUAGE sql;

CREATE OR REPLACE FUNCTION _apply_user_ratings(p_user_id integer, p_sign integer) RETURNS void AS $$
BEGIN
    UPDATE titles t
    SET rating_sum = t.rating_sum + p_sign * a.s,
        rating_count = t.rating_count + p_sign * a.c
    FROM (
        SELECT mi.title_id, SUM(mi.rating) AS s, COUNT(*) AS c
        FROM media_items mi
        WHERE mi.user_id = p_user_id AND mi.rating IS NOT NULL
        GROUP BY mi.title_id
    ) a
    WHERE t.id = a.title_id;

    INSERT INTO episode_rating_aggregates (title_id, season, episode, rating_sum, rating_count)
    SELECT mi.title_id, ew.season, ew.episode, p_sign * SUM(ew.rating), p_sign * COUNT(*)
    FROM episode_watches ew
    JOIN media_items mi ON mi.id = ew.media_item_id
    WHERE mi.user_id = p_user_id AND ew.rating IS NOT NULL
    GROUP BY mi.title_id, ew.season, ew.episode
    ON CONFLICT (title_id, season, episode) DO UPDATE
    SET rating_sum = episode_rating_aggregates.rating_sum + EXCLUDED.rating_sum,
        rating_count = episode_rating_aggregates.rating_count + EXCLUDED.rating_count;
END;
$$ LANGUAGE plpgsql;

CREATE OR REPLACE FUNCTION trg_users_ratings_banned() RETURNS trigger AS $$
BEGIN
    IF NEW.banned THEN
        PERFORM _apply_user_ratings(NEW.id, -1);
    ELSE
        PERFORM _apply_user_ratings(NEW.id, 1);
    END IF;
    RETURN NEW;
END;
$$ LANGUAGE plpgsql;

DROP TRIGGER IF EXISTS users_ratings_banned_update ON users;
CREATE TRIGGER users_ratings_banned_update
AFTER UPDATE ON users
FOR EACH ROW
WHEN (OLD.banned IS DISTINCT FROM NEW.banned)
EXECUTE FUNCTION trg_users_ratings_banned();

CREATE OR REPLACE FUNCTION trg_media_items_rating() RETURNS trigger AS $$
BEGIN
    IF NOT _rating_owner_counts(CASE WHEN TG_OP = 'DELETE' THEN OLD.user_id ELSE NEW.user_id END) THEN
        RETURN COALESCE(NEW, OLD);
    END IF;
    IF TG_OP = 'DELETE' THEN
        IF OLD.rating IS NOT NULL THEN
            UPDATE titles SET rating_sum = rating_sum - OLD.rating, rating_count = rating_count - 1
            WHERE id = OLD.title_id;
        END IF;
        RETURN OLD;
    ELSIF TG_OP = 'INSERT' THEN
        IF NEW.rating IS NOT NULL THEN
            UPDATE titles SET rating_sum = rating_sum + NEW.rating, rating_count = rating_count + 1
            WHERE id = NEW.title_id;
        END IF;
        RETURN NEW;
    ELSIF OLD.title_id IS DISTINCT FROM NEW.title_id THEN
        -- a relink or a title merge moved the entry: its overall rating and
        -- its episode ratings leave the old title and join the new one
        IF OLD.rating IS NOT NULL THEN
            UPDATE titles SET rating_sum = rating_sum - OLD.rating, rating_count = rating_count - 1
            WHERE id = OLD.title_id;
        END IF;
        IF NEW.rating IS NOT NULL THEN
            UPDATE titles SET rating_sum = rating_sum + NEW.rating, rating_count = rating_count + 1
            WHERE id = NEW.title_id;
        END IF;
        INSERT INTO episode_rating_aggregates (title_id, season, episode, rating_sum, rating_count)
        SELECT moved.title_id, ew.season, ew.episode, moved.sign * ew.rating, moved.sign
        FROM episode_watches ew
        CROSS JOIN (VALUES (OLD.title_id, -1), (NEW.title_id, 1)) AS moved(title_id, sign)
        WHERE ew.media_item_id = NEW.id AND ew.rating IS NOT NULL
        ON CONFLICT (title_id, season, episode) DO UPDATE
        SET rating_sum = episode_rating_aggregates.rating_sum + EXCLUDED.rating_sum,
            rating_count = episode_rating_aggregates.rating_count + EXCLUDED.rating_count;
        RETURN NEW;
    ELSE -- UPDATE, rating changed (guarded by the trigger's own WHEN clause)
        UPDATE titles
        SET rating_sum = rating_sum + COALESCE(NEW.rating, 0) - COALESCE(OLD.rating, 0),
            rating_count = rating_count
                + (CASE WHEN NEW.rating IS NOT NULL THEN 1 ELSE 0 END)
                - (CASE WHEN OLD.rating IS NOT NULL THEN 1 ELSE 0 END)
        WHERE id = NEW.title_id;
        RETURN NEW;
    END IF;
END;
$$ LANGUAGE plpgsql;

DROP TRIGGER IF EXISTS media_items_rating_iud ON media_items;
CREATE TRIGGER media_items_rating_iud
AFTER INSERT OR DELETE ON media_items
FOR EACH ROW EXECUTE FUNCTION trg_media_items_rating();

DROP TRIGGER IF EXISTS media_items_rating_update ON media_items;
CREATE TRIGGER media_items_rating_update
AFTER UPDATE ON media_items
FOR EACH ROW
WHEN (OLD.rating IS DISTINCT FROM NEW.rating OR OLD.title_id IS DISTINCT FROM NEW.title_id)
EXECUTE FUNCTION trg_media_items_rating();

CREATE OR REPLACE FUNCTION trg_episode_watches_rating() RETURNS trigger AS $$
DECLARE
    v_title_id integer;
    v_owner integer;
    v_season integer;
    v_episode integer;
    delta_sum integer;
    delta_count integer;
BEGIN
    IF TG_OP = 'DELETE' THEN
        IF OLD.rating IS NULL THEN
            RETURN OLD;
        END IF;
        SELECT title_id, user_id INTO v_title_id, v_owner FROM media_items WHERE id = OLD.media_item_id;
        v_season := OLD.season;
        v_episode := OLD.episode;
        delta_sum := -OLD.rating;
        delta_count := -1;
    ELSIF TG_OP = 'INSERT' THEN
        IF NEW.rating IS NULL THEN
            RETURN NEW;
        END IF;
        SELECT title_id, user_id INTO v_title_id, v_owner FROM media_items WHERE id = NEW.media_item_id;
        v_season := NEW.season;
        v_episode := NEW.episode;
        delta_sum := NEW.rating;
        delta_count := 1;
    ELSE -- UPDATE, rating changed (guarded by the trigger's own WHEN clause)
        SELECT title_id, user_id INTO v_title_id, v_owner FROM media_items WHERE id = NEW.media_item_id;
        v_season := NEW.season;
        v_episode := NEW.episode;
        delta_sum := COALESCE(NEW.rating, 0) - COALESCE(OLD.rating, 0);
        delta_count := (CASE WHEN NEW.rating IS NOT NULL THEN 1 ELSE 0 END)
                      - (CASE WHEN OLD.rating IS NOT NULL THEN 1 ELSE 0 END);
    END IF;

    IF v_title_id IS NULL OR NOT _rating_owner_counts(v_owner) THEN
        RETURN COALESCE(NEW, OLD);
    END IF;

    INSERT INTO episode_rating_aggregates (title_id, season, episode, rating_sum, rating_count)
    VALUES (v_title_id, v_season, v_episode, delta_sum, delta_count)
    ON CONFLICT (title_id, season, episode) DO UPDATE
    SET rating_sum = episode_rating_aggregates.rating_sum + EXCLUDED.rating_sum,
        rating_count = episode_rating_aggregates.rating_count + EXCLUDED.rating_count;

    RETURN COALESCE(NEW, OLD);
END;
$$ LANGUAGE plpgsql;

DROP TRIGGER IF EXISTS episode_watches_rating_iud ON episode_watches;
CREATE TRIGGER episode_watches_rating_iud
AFTER INSERT OR DELETE ON episode_watches
FOR EACH ROW EXECUTE FUNCTION trg_episode_watches_rating();

DROP TRIGGER IF EXISTS episode_watches_rating_update ON episode_watches;
CREATE TRIGGER episode_watches_rating_update
AFTER UPDATE ON episode_watches
FOR EACH ROW
WHEN (OLD.rating IS DISTINCT FROM NEW.rating)
EXECUTE FUNCTION trg_episode_watches_rating();
"""

# status_changes (item 58) keeps every status a library entry has had, with
# the moment it got it. A trigger, not Python calls: about ten code paths
# write media_items.status and a later one would forget to record it (the
# same reason as total_watch_minutes above). clock_timestamp() and not now():
# now() is the transaction's start, so two changes in one transaction would
# get the same moment and lose their order.
STATUS_HISTORY_TRIGGER_SQL = """
CREATE OR REPLACE FUNCTION trg_media_items_status_history() RETURNS trigger AS $$
BEGIN
    INSERT INTO status_changes (media_item_id, status, changed_at)
    VALUES (NEW.id, NEW.status, clock_timestamp());
    RETURN NEW;
END;
$$ LANGUAGE plpgsql;

DROP TRIGGER IF EXISTS media_items_status_history_insert ON media_items;
CREATE TRIGGER media_items_status_history_insert
AFTER INSERT ON media_items
FOR EACH ROW EXECUTE FUNCTION trg_media_items_status_history();

DROP TRIGGER IF EXISTS media_items_status_history_update ON media_items;
CREATE TRIGGER media_items_status_history_update
AFTER UPDATE ON media_items
FOR EACH ROW
WHEN (OLD.status IS DISTINCT FROM NEW.status)
EXECUTE FUNCTION trg_media_items_status_history();
"""

STATUS_HISTORY_TEARDOWN_SQL = """
DROP TRIGGER IF EXISTS media_items_status_history_update ON media_items;
DROP TRIGGER IF EXISTS media_items_status_history_insert ON media_items;
DROP FUNCTION IF EXISTS trg_media_items_status_history();
"""
