#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/12/09 12:00:00.000000
Revised: 2026/12/09 01:56:03.458160

Banned accounts leave ratings out: titles.rating_sum/rating_count and
episode_rating_aggregates count only ratings whose owner isn't banned. The
rating triggers skip a banned owner, a new users trigger moves a user's
contributions out on a ban and back in on an unban, and the totals are recounted
once here. Downgrade restores the triggers that count every owner and recounts.
"""

from collections.abc import Sequence

from alembic import op

# revision identifiers, used by Alembic.
revision: str = "ebf19d9add86"
down_revision: str | Sequence[str] | None = "2b8d5f0c7e13"
branch_labels: str | Sequence[str] | None = None
depends_on: str | Sequence[str] | None = None

# Frozen copies, never imported from renar_backend.db_triggers (which holds
# today's SQL and may name columns a later migration adds).
_BANNED_EXCLUDED_SQL = """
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

_EVERY_OWNER_SQL = """
CREATE OR REPLACE FUNCTION trg_media_items_rating() RETURNS trigger AS $$
BEGIN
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
    v_season integer;
    v_episode integer;
    delta_sum integer;
    delta_count integer;
BEGIN
    IF TG_OP = 'DELETE' THEN
        IF OLD.rating IS NULL THEN
            RETURN OLD;
        END IF;
        SELECT title_id INTO v_title_id FROM media_items WHERE id = OLD.media_item_id;
        v_season := OLD.season;
        v_episode := OLD.episode;
        delta_sum := -OLD.rating;
        delta_count := -1;
    ELSIF TG_OP = 'INSERT' THEN
        IF NEW.rating IS NULL THEN
            RETURN NEW;
        END IF;
        SELECT title_id INTO v_title_id FROM media_items WHERE id = NEW.media_item_id;
        v_season := NEW.season;
        v_episode := NEW.episode;
        delta_sum := NEW.rating;
        delta_count := 1;
    ELSE -- UPDATE, rating changed (guarded by the trigger's own WHEN clause)
        SELECT title_id INTO v_title_id FROM media_items WHERE id = NEW.media_item_id;
        v_season := NEW.season;
        v_episode := NEW.episode;
        delta_sum := COALESCE(NEW.rating, 0) - COALESCE(OLD.rating, 0);
        delta_count := (CASE WHEN NEW.rating IS NOT NULL THEN 1 ELSE 0 END)
                      - (CASE WHEN OLD.rating IS NOT NULL THEN 1 ELSE 0 END);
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

_DROP_NEW_SQL = """
DROP TRIGGER IF EXISTS users_ratings_banned_update ON users;
DROP FUNCTION IF EXISTS trg_users_ratings_banned();
DROP FUNCTION IF EXISTS _apply_user_ratings(integer, integer);
DROP FUNCTION IF EXISTS _rating_owner_counts(integer);
"""

_RECOUNT_SQL = """
UPDATE titles SET rating_sum = 0, rating_count = 0;
UPDATE titles t
SET rating_sum = a.s, rating_count = a.c
FROM (
    SELECT mi.title_id, SUM(mi.rating) AS s, COUNT(*) AS c
    FROM media_items mi
    JOIN users u ON u.id = mi.user_id
    WHERE mi.rating IS NOT NULL@@FILTER@@
    GROUP BY mi.title_id
) a
WHERE t.id = a.title_id;
DELETE FROM episode_rating_aggregates;
INSERT INTO episode_rating_aggregates (title_id, season, episode, rating_sum, rating_count)
SELECT mi.title_id, ew.season, ew.episode, SUM(ew.rating), COUNT(*)
FROM episode_watches ew
JOIN media_items mi ON mi.id = ew.media_item_id
JOIN users u ON u.id = mi.user_id
WHERE ew.rating IS NOT NULL@@FILTER@@
GROUP BY mi.title_id, ew.season, ew.episode;
"""


def _recount(banned_excluded: bool) -> str:
    return _RECOUNT_SQL.replace("@@FILTER@@", " AND NOT u.banned" if banned_excluded else "")


def upgrade() -> None:
    op.execute(_BANNED_EXCLUDED_SQL)
    op.execute(_recount(banned_excluded=True))


def downgrade() -> None:
    # Puts the every-owner triggers back and recounts with every owner's ratings.
    op.execute(_DROP_NEW_SQL)
    op.execute(_EVERY_OWNER_SQL)
    op.execute(_recount(banned_excluded=False))
