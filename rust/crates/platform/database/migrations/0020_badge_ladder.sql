/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/29 12:33:04.588471
+ Revised: 	2026/12/29 15:34:02.354591
*/

-- The badges have eleven levels, which begin lower and go much higher than the three there were, and history that was brought
-- from elsewhere counts for those that need no tap.

-- A file of Renar's own export can be edited, so what it restores earns nothing, whatever it says of itself.
ALTER TABLE episode_watches ADD COLUMN from_export boolean;

-- Of what was restored before this: another service's import writes no first event for an episode, Renar's own does.
UPDATE episode_watches AS restored SET from_export = true
FROM watch_events AS first
WHERE restored.date_origin = 'imported' AND first.media_item_id = restored.media_item_id
    AND first.season = restored.season AND first.episode = restored.episode
    AND first.is_initial AND first.date_origin = 'imported';

-- When a level was first complete: its owner has all that the show allows, and was told so. That happens once.
ALTER TABLE user_badges ADD COLUMN completed_at timestamp with time zone;

-- How many regular episodes a show has, which is how high its badges can go. `changes` counts how often one of them was
-- added, dated otherwise or taken away: whatever was worked out from them at another number is worked out again.
CREATE TABLE title_episode_counts (
    title_id integer NOT NULL,
    regular integer NOT NULL,
    changes bigint DEFAULT 0 NOT NULL,
    CONSTRAINT title_episode_counts_pkey PRIMARY KEY (title_id),
    CONSTRAINT title_episode_counts_title_id_fkey FOREIGN KEY (title_id) REFERENCES titles(id) ON DELETE CASCADE
);

INSERT INTO title_episode_counts (title_id, regular)
SELECT title_id, count(*) FROM episodes WHERE season >= 1 GROUP BY title_id;

-- Up to which day an account has everything of a show that a badge asks for: its first episode of that day or later is
-- missing. An episode that airs ends it by itself, so nothing is written when one does.
CREATE TABLE badge_completions (
    user_id integer NOT NULL,
    badge_code character varying(40) NOT NULL,
    title_id integer NOT NULL,
    episode_changes bigint NOT NULL,
    complete_until date NOT NULL,
    CONSTRAINT badge_completions_pkey PRIMARY KEY (user_id, badge_code, title_id),
    CONSTRAINT badge_completions_user_id_fkey FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE,
    CONSTRAINT badge_completions_title_id_fkey FOREIGN KEY (title_id) REFERENCES titles(id) ON DELETE CASCADE
);

CREATE INDEX ix_badge_completions_title_id ON badge_completions USING btree (title_id);

-- The titles of these episodes, each with how many it has more, or fewer.
CREATE FUNCTION _count_regular_episodes(p_titles integer[], p_signs integer[]) RETURNS void
    LANGUAGE sql
    AS $$
    INSERT INTO title_episode_counts AS counted (title_id, regular, changes)
    SELECT t.id, sum(given.sign), 1 FROM unnest(p_titles, p_signs) AS given (title_id, sign)
        JOIN titles t ON t.id = given.title_id
    GROUP BY t.id ORDER BY t.id
    ON CONFLICT (title_id) DO UPDATE
        SET regular = counted.regular + excluded.regular, changes = counted.changes + 1;
$$;

CREATE FUNCTION trg_episodes_count_insert() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    PERFORM _count_regular_episodes(array_agg(title_id), array_agg(1)) FROM new_episodes WHERE season >= 1;
    RETURN NULL;
END;
$$;

-- With fewer episodes a show may be complete all at once, also when the one that went was still to come: whoever has the
-- title has their history looked at.
CREATE FUNCTION trg_episodes_count_delete() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    PERFORM _count_regular_episodes(array_agg(title_id), array_agg(-1)) FROM old_episodes WHERE season >= 1;
    INSERT INTO title_fact_changes (title_id, changed_at)
    SELECT id, clock_timestamp() FROM titles
    WHERE id IN (SELECT title_id FROM old_episodes WHERE season >= 1) ORDER BY id
    ON CONFLICT (title_id) DO UPDATE SET changed_at = excluded.changed_at;
    RETURN NULL;
END;
$$;

-- One that is of another title, has another number or another day is an old one less and a new one more.
CREATE FUNCTION trg_episodes_count_update() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    PERFORM _count_regular_episodes(array_agg(changed.title_id), array_agg(changed.sign))
    FROM (
        SELECT title_id, sum(sign)::integer AS sign FROM (
            SELECT title_id, season, episode_number, air_date, -1 FROM old_episodes
            UNION ALL SELECT title_id, season, episode_number, air_date, 1 FROM new_episodes
        ) AS side (title_id, season, number, air_date, sign)
        WHERE season >= 1 GROUP BY title_id, season, number, air_date HAVING sum(sign) <> 0
    ) AS changed;
    RETURN NULL;
END;
$$;

CREATE TRIGGER episodes_count_insert AFTER INSERT ON episodes REFERENCING NEW TABLE AS new_episodes
    FOR EACH STATEMENT EXECUTE FUNCTION trg_episodes_count_insert();

CREATE TRIGGER episodes_count_delete AFTER DELETE ON episodes REFERENCING OLD TABLE AS old_episodes
    FOR EACH STATEMENT EXECUTE FUNCTION trg_episodes_count_delete();

CREATE TRIGGER episodes_count_update AFTER UPDATE ON episodes
    REFERENCING OLD TABLE AS old_episodes NEW TABLE AS new_episodes
    FOR EACH STATEMENT EXECUTE FUNCTION trg_episodes_count_update();

-- Whose levels aren't news: they come of an import, or of this change, and not of what somebody just did. What was tapped
-- since the line was written is told all the same.
ALTER TABLE badge_dues ADD COLUMN is_quiet boolean DEFAULT false NOT NULL;

-- What was watched without a tap here and counts all the same: from another service, or from before Renar kept where a date
-- comes from.
CREATE FUNCTION _is_brought(p_origin dateorigin, p_from_export boolean) RETURNS boolean
    LANGUAGE sql IMMUTABLE
    AS $$ SELECT (p_origin IS NULL OR p_origin = 'imported') AND p_from_export IS NOT TRUE; $$;

-- The accounts before their lines, in order, as in 0006_badge_dues.
CREATE FUNCTION _due_for_brought(p_entries integer[]) RETURNS void
    LANGUAGE plpgsql
    AS $$
BEGIN
    IF p_entries IS NULL THEN
        RETURN;
    END IF;
    PERFORM FROM users WHERE id IN (SELECT user_id FROM media_items WHERE id = ANY(p_entries))
        ORDER BY id FOR NO KEY UPDATE;
    INSERT INTO badge_dues (user_id, is_quiet)
    SELECT DISTINCT user_id, true FROM media_items WHERE id = ANY(p_entries) ORDER BY user_id
    ON CONFLICT (user_id) DO UPDATE SET first_event = NULL, is_quiet = true;
END;
$$;

CREATE FUNCTION trg_episode_watches_due_insert() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    PERFORM _due_for_brought(array_agg(DISTINCT media_item_id)) FROM new_watches WHERE _is_brought(date_origin, from_export);
    RETURN NULL;
END;
$$;

CREATE FUNCTION trg_episode_watches_due_delete() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    PERFORM _due_for_brought(array_agg(DISTINCT media_item_id)) FROM old_watches WHERE _is_brought(date_origin, from_export);
    RETURN NULL;
END;
$$;

CREATE FUNCTION trg_episode_watches_due_change() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    PERFORM _due_for_brought(ARRAY[OLD.media_item_id, NEW.media_item_id]);
    RETURN NULL;
END;
$$;

CREATE TRIGGER episode_watches_due_insert AFTER INSERT ON episode_watches REFERENCING NEW TABLE AS new_watches
    FOR EACH STATEMENT EXECUTE FUNCTION trg_episode_watches_due_insert();

CREATE TRIGGER episode_watches_due_delete AFTER DELETE ON episode_watches REFERENCING OLD TABLE AS old_watches
    FOR EACH STATEMENT EXECUTE FUNCTION trg_episode_watches_due_delete();

CREATE TRIGGER episode_watches_due_change AFTER UPDATE ON episode_watches
    FOR EACH ROW WHEN ((_is_brought(old.date_origin, old.from_export) OR _is_brought(new.date_origin, new.from_export))
        AND (old.media_item_id, old.season, old.episode, old.watched_at, old.utc_offset_minutes, old.date_origin, old.from_export)
            IS DISTINCT FROM
            (new.media_item_id, new.season, new.episode, new.watched_at, new.utc_offset_minutes, new.date_origin, new.from_export))
    EXECUTE FUNCTION trg_episode_watches_due_change();

CREATE OR REPLACE FUNCTION trg_media_items_due_move() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    IF EXISTS (SELECT FROM watch_events WHERE media_item_id = NEW.id AND date_origin = 'marked')
        OR EXISTS (SELECT FROM episode_watches WHERE media_item_id = NEW.id AND _is_brought(date_origin, from_export)) THEN
        PERFORM FROM users WHERE id = NEW.user_id FOR NO KEY UPDATE;
        INSERT INTO badge_dues (user_id) VALUES (NEW.user_id)
        ON CONFLICT (user_id) DO UPDATE SET first_event = NULL;
    END IF;
    RETURN NULL;
END;
$$;

-- Up to which change of a title the watches brought of it were looked at. A catalogue often gives a show's episodes only
-- after the import that had its watches, and whoever imported may never tap anything.
ALTER TABLE title_fact_changes ADD COLUMN looked_at timestamp with time zone;
UPDATE title_fact_changes SET looked_at = changed_at;
CREATE INDEX ix_title_fact_changes_waiting ON title_fact_changes USING btree (changed_at)
    WHERE looked_at IS DISTINCT FROM changed_at;

-- The badges held become the highest level that their old count reaches. They wait at 101 to 103 meanwhile, so that no two
-- of one badge meet.
UPDATE user_badges SET tier = tier + 100
WHERE badge_code IN ('on_air', 'binge', 'premiere_night', 'finale') AND tier <= 3;

-- 5, 10 and 20 episodes on air are Bronze, Silver and Gold; in a day they are Iron, Bronze and Silver.
UPDATE user_badges SET tier = tier - CASE badge_code WHEN 'on_air' THEN 97 ELSE 98 END
WHERE badge_code IN ('on_air', 'binge') AND tier > 100;

-- A showcased badge keeps its place on its best level, the first of its places when it had several.
WITH placed AS (
    SELECT shown.id, shown.showcase_position AS place, best.id AS best
    FROM user_badges AS shown CROSS JOIN LATERAL (
        SELECT id FROM user_badges WHERE user_id = shown.user_id AND badge_code = shown.badge_code
            AND title_id IS NOT DISTINCT FROM shown.title_id ORDER BY tier DESC LIMIT 1) AS best
    WHERE shown.showcase_position IS NOT NULL AND best.id <> shown.id
        AND shown.badge_code IN ('on_air', 'binge', 'premiere_night', 'finale')
), freed AS (
    UPDATE user_badges SET showcase_position = NULL FROM placed WHERE user_badges.id = placed.id
    RETURNING placed.best, placed.place
)
UPDATE user_badges SET showcase_position = least(showcase_position, moved.place)
FROM (SELECT best, min(place) AS place FROM freed GROUP BY best) AS moved WHERE id = moved.best;

-- Five premieres and ten are both Iron, which was reached with the fifth.
UPDATE user_badges AS kept SET earned_at = least(kept.earned_at, gone.earned_at)
FROM user_badges AS gone WHERE kept.badge_code = 'premiere_night' AND kept.tier = 103
    AND gone.badge_code = 'premiere_night' AND gone.tier = 102 AND gone.user_id = kept.user_id;
DELETE FROM user_badges AS gone USING user_badges AS kept WHERE gone.badge_code = 'premiere_night' AND gone.tier = 102
    AND kept.badge_code = 'premiere_night' AND kept.tier = 103 AND gone.user_id = kept.user_id;

-- Five and ten finales are Iron and Bronze.
UPDATE user_badges SET tier = CASE WHEN badge_code = 'finale' AND tier = 103 THEN 4 ELSE 3 END
WHERE badge_code IN ('premiere_night', 'finale') AND tier IN (102, 103);

-- A single premiere or finale is no level any more. Whoever has a second one by now has the first level since then, in
-- the place of the old one.
WITH lone AS (
    SELECT id, user_id, badge_code FROM user_badges WHERE badge_code IN ('premiere_night', 'finale') AND tier = 101
), watched AS (
    SELECT mi.user_id, mi.title_id, w.season, w.episode, w.watched_at, w.utc_offset_minutes
    FROM watch_events w JOIN media_items mi ON mi.id = w.media_item_id
    WHERE mi.user_id IN (SELECT user_id FROM lone) AND w.date_origin = 'marked' AND w.watched_at >= '2020-01-01Z'
    UNION ALL
    SELECT mi.user_id, mi.title_id, w.season, w.episode, w.watched_at, w.utc_offset_minutes
    FROM episode_watches w JOIN media_items mi ON mi.id = w.media_item_id
    WHERE mi.user_id IN (SELECT user_id FROM lone) AND _is_brought(w.date_origin, w.from_export)
), on_air AS (
    SELECT watched.user_id, watched.title_id, watched.season, watched.episode, watched.watched_at
    FROM watched JOIN episodes e ON e.title_id = watched.title_id AND e.season = watched.season
        AND e.episode_number = watched.episode
    WHERE (watched.watched_at AT TIME ZONE 'UTC' + make_interval(mins => coalesce(watched.utc_offset_minutes, 0)))::date
        - e.air_date BETWEEN 0 AND 1 AND watched.watched_at <= now() + interval '1 day'
), last AS (
    SELECT DISTINCT ON (e.title_id) e.title_id, e.season, e.episode_number
    FROM episodes e JOIN titles t ON t.id = e.title_id
    WHERE t.show_status IN ('Ended', 'Canceled') AND e.air_date IS NOT NULL
        AND e.title_id IN (SELECT title_id FROM on_air)
    ORDER BY e.title_id, e.season DESC, e.episode_number DESC
), shows AS (
    SELECT user_id, 'premiere_night' AS badge_code, min(watched_at) AS at FROM on_air
    WHERE episode = 1 AND season <> 0 GROUP BY user_id, title_id
    UNION ALL
    SELECT on_air.user_id, 'finale', min(on_air.watched_at) FROM on_air
        JOIN last ON last.title_id = on_air.title_id AND last.season = on_air.season
            AND last.episode_number = on_air.episode
    GROUP BY on_air.user_id, on_air.title_id
), numbered AS (
    SELECT user_id, badge_code, at, row_number() OVER (PARTITION BY user_id, badge_code ORDER BY at) AS number FROM shows
)
UPDATE user_badges SET tier = 1, earned_at = numbered.at
FROM lone JOIN numbered ON numbered.user_id = lone.user_id AND numbered.badge_code = lone.badge_code
WHERE user_badges.id = lone.id AND numbered.number = 2
    AND NOT EXISTS (SELECT FROM user_badges AS better WHERE better.user_id = lone.user_id
        AND better.badge_code = lone.badge_code AND better.id <> lone.id);
DELETE FROM user_badges WHERE badge_code IN ('premiere_night', 'finale') AND tier = 101;

-- Everybody's history is read once more, by the server, for the levels that are new and the days of those that changed.
INSERT INTO badge_dues (user_id, is_quiet)
SELECT id, true FROM users WHERE EXISTS (SELECT FROM media_items WHERE user_id = users.id) ORDER BY id
ON CONFLICT (user_id) DO UPDATE SET first_event = NULL, is_quiet = true;

-- PostgreSQL knows nothing yet of the table that was filled here.
ANALYZE title_episode_counts, badge_dues;
