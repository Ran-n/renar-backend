/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/28 00:59:27.978123
+ Revised: 	2026/12/28 04:41:27.195138
*/

-- Taking away many entries or watches at once: an account's whole library, or the entries of whoever has two titles that
-- are joined. Each account, title and total is written once for a statement, not once for each row, and always in this
-- order: accounts, titles, totals, each by number ("The order of locks" in docs/rust-server.md).
--
-- The statements are planned each time (EXECUTE): a plan kept from one row would go through fifty thousand one by one.

DROP TRIGGER media_items_rating_iud ON media_items;
DROP TRIGGER media_items_watch_minutes_iud ON media_items;
-- An entry can't go before its watches, so there was never anything left to correct.
DROP TRIGGER media_items_correction_delete ON media_items;
DROP FUNCTION trg_media_items_correction_delete();
DROP TRIGGER episode_watches_rating_iud ON episode_watches;
DROP TRIGGER episode_watches_correction_delete ON episode_watches;
DROP FUNCTION trg_episode_watches_correction_delete();

-- What one entry changes of its title. The deletion of entries has a function of its own below.
CREATE OR REPLACE FUNCTION trg_media_items_rating() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    IF NOT _rating_owner_counts(NEW.user_id) THEN
        RETURN NEW;
    END IF;
    IF TG_OP = 'INSERT' THEN
        IF NEW.rating IS NOT NULL THEN
            UPDATE titles SET rating_sum = rating_sum + NEW.rating, rating_count = rating_count + 1
            WHERE id = NEW.title_id;
        END IF;
        RETURN NEW;
    ELSIF OLD.title_id IS DISTINCT FROM NEW.title_id THEN
        -- A relink or a join of two titles moved the entry: its grade and those of its episodes leave the old title for the
        -- new one, the totals by number.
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
        ORDER BY moved.title_id, ew.season, ew.episode
        ON CONFLICT (title_id, season, episode) DO UPDATE
        SET rating_sum = episode_rating_aggregates.rating_sum + EXCLUDED.rating_sum,
            rating_count = episode_rating_aggregates.rating_count + EXCLUDED.rating_count;
        RETURN NEW;
    ELSE -- The grade changed: the trigger's own condition says so.
        UPDATE titles
        SET rating_sum = rating_sum + COALESCE(NEW.rating, 0) - COALESCE(OLD.rating, 0),
            rating_count = rating_count
                + (CASE WHEN NEW.rating IS NOT NULL THEN 1 ELSE 0 END)
                - (CASE WHEN OLD.rating IS NOT NULL THEN 1 ELSE 0 END)
        WHERE id = NEW.title_id;
        RETURN NEW;
    END IF;
END;
$$;

CREATE TRIGGER media_items_rating_insert AFTER INSERT ON media_items
    FOR EACH ROW EXECUTE FUNCTION trg_media_items_rating();
CREATE TRIGGER media_items_watch_minutes_insert AFTER INSERT ON media_items
    FOR EACH ROW EXECUTE FUNCTION trg_media_items_watch_minutes();
CREATE TRIGGER episode_watches_rating_insert AFTER INSERT ON episode_watches
    FOR EACH ROW EXECUTE FUNCTION trg_episode_watches_rating();

CREATE FUNCTION trg_media_items_gone() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    IF NOT EXISTS (SELECT FROM old_entries) THEN
        RETURN NULL;
    END IF;
    EXECUTE 'SELECT FROM users WHERE id IN (SELECT user_id FROM old_entries) ORDER BY id FOR NO KEY UPDATE';
    EXECUTE 'UPDATE users SET total_watch_minutes = users.total_watch_minutes - gone.minutes
        FROM (SELECT o.user_id, sum(_watch_minutes_contribution(o.status::text, o.episodes_watched,
                    t.media_type::text, t.runtime_minutes, t.total_episodes))::bigint AS minutes
                FROM old_entries o JOIN titles t ON t.id = o.title_id GROUP BY o.user_id) AS gone
        WHERE users.id = gone.user_id AND gone.minutes <> 0';
    IF EXISTS (SELECT FROM old_entries WHERE rating IS NOT NULL) THEN
        EXECUTE 'SELECT FROM titles WHERE id IN (SELECT title_id FROM old_entries WHERE rating IS NOT NULL)
            ORDER BY id FOR NO KEY UPDATE';
        -- The grades of a suspended account were taken out when it was.
        EXECUTE 'UPDATE titles SET rating_sum = titles.rating_sum - gone.total,
                rating_count = titles.rating_count - gone.count
            FROM (SELECT o.title_id, sum(o.rating) AS total, count(*) AS count
                    FROM old_entries o JOIN users u ON u.id = o.user_id
                    WHERE o.rating IS NOT NULL AND NOT u.banned GROUP BY o.title_id) AS gone
            WHERE titles.id = gone.title_id';
    END IF;
    RETURN NULL;
END;
$$;

CREATE FUNCTION trg_episode_watches_gone() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    IF NOT EXISTS (SELECT FROM old_watches) THEN
        RETURN NULL;
    END IF;
    EXECUTE 'SELECT FROM users WHERE id IN (SELECT mi.user_id FROM old_watches w JOIN media_items mi
            ON mi.id = w.media_item_id) ORDER BY id FOR NO KEY UPDATE';
    EXECUTE 'UPDATE users SET total_watch_minutes = users.total_watch_minutes - gone.minutes
        FROM (SELECT mi.user_id, sum(_watch_correction(e.runtime_minutes, t.runtime_minutes))::bigint AS minutes
                FROM old_watches w JOIN media_items mi ON mi.id = w.media_item_id
                JOIN titles t ON t.id = mi.title_id
                JOIN episodes e ON e.title_id = mi.title_id AND e.season = w.season AND e.episode_number = w.episode
                WHERE e.runtime_minutes IS NOT NULL GROUP BY mi.user_id) AS gone
        WHERE users.id = gone.user_id AND gone.minutes <> 0';
    IF EXISTS (SELECT FROM old_watches WHERE rating IS NOT NULL) THEN
        EXECUTE 'INSERT INTO episode_rating_aggregates (title_id, season, episode, rating_sum, rating_count)
            SELECT mi.title_id, w.season, w.episode, -sum(w.rating), -count(*)
            FROM old_watches w JOIN media_items mi ON mi.id = w.media_item_id JOIN users u ON u.id = mi.user_id
            WHERE w.rating IS NOT NULL AND NOT u.banned
            GROUP BY mi.title_id, w.season, w.episode ORDER BY mi.title_id, w.season, w.episode
            ON CONFLICT (title_id, season, episode) DO UPDATE
            SET rating_sum = episode_rating_aggregates.rating_sum + excluded.rating_sum,
                rating_count = episode_rating_aggregates.rating_count + excluded.rating_count';
    END IF;
    RETURN NULL;
END;
$$;

-- Before media_items_trackers_delete, by its name: the count of a title's people comes after the title.
CREATE TRIGGER media_items_gone AFTER DELETE ON media_items REFERENCING OLD TABLE AS old_entries
    FOR EACH STATEMENT EXECUTE FUNCTION trg_media_items_gone();
CREATE TRIGGER episode_watches_gone AFTER DELETE ON episode_watches REFERENCING OLD TABLE AS old_watches
    FOR EACH STATEMENT EXECUTE FUNCTION trg_episode_watches_gone();

-- A suspension takes an account's grades out of every title it graded, and its end puts them back: by number, so that two
-- at once wait for each other instead of blocking each other.
CREATE OR REPLACE FUNCTION _apply_user_ratings(p_user_id integer, p_sign integer) RETURNS void
    LANGUAGE plpgsql
    AS $$
BEGIN
    PERFORM FROM titles
        WHERE id IN (SELECT title_id FROM media_items WHERE user_id = p_user_id AND rating IS NOT NULL)
        ORDER BY id FOR NO KEY UPDATE;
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
    GROUP BY mi.title_id, ew.season, ew.episode ORDER BY mi.title_id, ew.season, ew.episode
    ON CONFLICT (title_id, season, episode) DO UPDATE
    SET rating_sum = episode_rating_aggregates.rating_sum + EXCLUDED.rating_sum,
        rating_count = episode_rating_aggregates.rating_count + EXCLUDED.rating_count;
END;
$$;
