/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/27 16:46:00.470127
+ Revised: 	2026/12/27 21:29:40.326124
*/

-- What a catalogue changes of a title is felt by everyone who has it. A few are brought up to date at once; for more, what
-- each is owed waits in a table, and the server hands it out in batches (Database::hand_out_minutes).

-- Minutes to add to an account's total. It has no foreign key: checking it would lock every one of the accounts, which is
-- what this avoids. What is owed to an account that is gone goes to nobody.
CREATE TABLE owed_watch_minutes (
    id bigint GENERATED ALWAYS AS IDENTITY,
    user_id integer NOT NULL,
    minutes bigint NOT NULL,
    CONSTRAINT owed_watch_minutes_pkey PRIMARY KEY (id)
);

-- The titles of which some entries may still need another status, those after this one.
CREATE TABLE unsettled_titles (
    title_id integer NOT NULL,
    after_entry integer NOT NULL,
    CONSTRAINT unsettled_titles_pkey PRIMARY KEY (title_id),
    CONSTRAINT unsettled_titles_title_id_fkey FOREIGN KEY (title_id) REFERENCES titles(id) ON DELETE CASCADE
);

-- One made beforehand that failed halfway is still there under its name, and answers nothing: it goes first.
DO $$
DECLARE
    broken name;
BEGIN
    FOR broken IN SELECT c.relname FROM pg_index i JOIN pg_class c ON c.oid = i.indexrelid
            JOIN pg_namespace n ON n.oid = c.relnamespace
        WHERE NOT i.indisvalid AND n.nspname = current_schema() AND c.relname IN ('ix_media_items_title_id_id')
    LOOP
        EXECUTE format('DROP INDEX %I', broken);
    END LOOP;
END
$$;

-- Going through a title's entries in steps, each from where the last one ended.
CREATE INDEX IF NOT EXISTS ix_media_items_title_id_id ON media_items USING btree (title_id, id);
DROP INDEX IF EXISTS ix_media_items_title_id;

-- How many accounts are brought up to date at once.
CREATE FUNCTION _shared_at_once() RETURNS integer
    LANGUAGE sql IMMUTABLE
    AS $$ SELECT 1000; $$;

-- It takes the accounts in order, so two of these wait for each other instead of blocking each other.
CREATE FUNCTION _add_watch_minutes(p_users integer[], p_minutes bigint[]) RETURNS void
    LANGUAGE plpgsql
    AS $$
BEGIN
    PERFORM FROM users WHERE id = ANY(p_users) ORDER BY id FOR NO KEY UPDATE;
    UPDATE users SET total_watch_minutes = users.total_watch_minutes + given.minutes
    FROM (
        SELECT user_id, sum(minutes)::bigint AS minutes FROM unnest(p_users, p_minutes) AS owed (user_id, minutes)
        GROUP BY user_id
    ) AS given
    WHERE users.id = given.user_id AND given.minutes <> 0;
END;
$$;

CREATE FUNCTION _share_watch_minutes(p_users integer[], p_minutes bigint[]) RETURNS void
    LANGUAGE plpgsql
    AS $$
BEGIN
    IF p_users IS NULL THEN
        RETURN;
    END IF;
    IF cardinality(p_users) <= _shared_at_once() THEN
        PERFORM _add_watch_minutes(p_users, p_minutes);
    ELSE
        INSERT INTO owed_watch_minutes (user_id, minutes) SELECT * FROM unnest(p_users, p_minutes);
    END IF;
END;
$$;

CREATE OR REPLACE FUNCTION trg_titles_watch_minutes() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
DECLARE
    owners integer[];
    changes bigint[];
BEGIN
    SELECT array_agg(d.user_id), array_agg(d.delta) INTO owners, changes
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
        WHERE mi.title_id = NEW.id AND (mi.status = 'completed' OR mi.episodes_watched <> 0)
    ) AS d
    WHERE d.delta <> 0;
    PERFORM _share_watch_minutes(owners, changes);
    RETURN NEW;
END;
$$;

CREATE OR REPLACE FUNCTION trg_titles_correction() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
DECLARE
    old_r integer := COALESCE(OLD.runtime_minutes, 40);
    new_r integer := COALESCE(NEW.runtime_minutes, 40);
    owners integer[];
    changes bigint[];
BEGIN
    IF old_r <> new_r THEN
        SELECT array_agg(d.user_id), array_agg(-(new_r - old_r) * d.n) INTO owners, changes
        FROM (
            SELECT mi.user_id, COUNT(*) AS n
            FROM media_items mi
            JOIN episode_watches ew ON ew.media_item_id = mi.id
            JOIN episodes e ON e.title_id = mi.title_id AND e.season = ew.season AND e.episode_number = ew.episode
            WHERE mi.title_id = NEW.id AND e.runtime_minutes IS NOT NULL
            GROUP BY mi.user_id
        ) AS d;
        PERFORM _share_watch_minutes(owners, changes);
    END IF;
    RETURN NEW;
END;
$$;

-- What a change of episodes' lengths makes of the totals: what counts now with 1, what no longer does with -1. It goes from
-- the people to what each of them watched: from the episodes, everyone would be asked about every one of them.
CREATE FUNCTION _share_corrections(
    p_titles integer[], p_seasons integer[], p_numbers integer[], p_runtimes integer[], p_signs integer[]
) RETURNS void
    LANGUAGE plpgsql
    AS $$
DECLARE
    owners integer[];
    changes bigint[];
BEGIN
    IF p_titles IS NULL THEN
        RETURN;
    END IF;
    SELECT array_agg(d.user_id), array_agg(d.delta) INTO owners, changes
    FROM (
        SELECT watched.user_id, SUM(e.sign * _watch_correction(e.runtime, t.runtime_minutes))::bigint AS delta
        FROM (
            SELECT mi.user_id, mi.title_id, ew.season, ew.episode
            FROM media_items mi JOIN episode_watches ew ON ew.media_item_id = mi.id
            WHERE mi.title_id = ANY(p_titles) OFFSET 0
        ) AS watched
        JOIN unnest(p_titles, p_seasons, p_numbers, p_runtimes, p_signs)
            AS e (title_id, season, number, runtime, sign)
            ON e.title_id = watched.title_id AND e.season = watched.season AND e.number = watched.episode
        JOIN titles t ON t.id = e.title_id
        GROUP BY watched.user_id
    ) AS d
    WHERE d.delta <> 0;
    PERFORM _share_watch_minutes(owners, changes);
END;
$$;

-- Once for all the episodes of a statement, instead of once for each.
CREATE FUNCTION trg_episodes_minutes_insert() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    PERFORM _share_corrections(array_agg(title_id), array_agg(season), array_agg(episode_number),
        array_agg(runtime_minutes), array_agg(1))
    FROM new_episodes WHERE runtime_minutes IS NOT NULL;
    RETURN NULL;
END;
$$;

CREATE FUNCTION trg_episodes_minutes_delete() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    PERFORM _share_corrections(array_agg(title_id), array_agg(season), array_agg(episode_number),
        array_agg(runtime_minutes), array_agg(-1))
    FROM old_episodes WHERE runtime_minutes IS NOT NULL;
    RETURN NULL;
END;
$$;

CREATE FUNCTION trg_episodes_minutes_update() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    PERFORM _share_corrections(array_agg(side.title_id), array_agg(side.season), array_agg(side.number),
        array_agg(side.runtime), array_agg(side.sign))
    FROM old_episodes AS o JOIN new_episodes AS n USING (id)
    CROSS JOIN LATERAL (VALUES
        (o.title_id, o.season, o.episode_number, o.runtime_minutes, -1),
        (n.title_id, n.season, n.episode_number, n.runtime_minutes, 1)
    ) AS side (title_id, season, number, runtime, sign)
    WHERE (o.title_id, o.season, o.episode_number, o.runtime_minutes)
            IS DISTINCT FROM (n.title_id, n.season, n.episode_number, n.runtime_minutes)
        AND side.runtime IS NOT NULL;
    RETURN NULL;
END;
$$;

DROP TRIGGER episodes_correction_iud ON episodes;
DROP TRIGGER episodes_correction_update ON episodes;
DROP FUNCTION trg_episodes_correction();

CREATE TRIGGER episodes_minutes_insert AFTER INSERT ON episodes REFERENCING NEW TABLE AS new_episodes
    FOR EACH STATEMENT EXECUTE FUNCTION trg_episodes_minutes_insert();

CREATE TRIGGER episodes_minutes_delete AFTER DELETE ON episodes REFERENCING OLD TABLE AS old_episodes
    FOR EACH STATEMENT EXECUTE FUNCTION trg_episodes_minutes_delete();

CREATE TRIGGER episodes_minutes_update AFTER UPDATE ON episodes
    REFERENCING OLD TABLE AS old_episodes NEW TABLE AS new_episodes
    FOR EACH STATEMENT EXECUTE FUNCTION trg_episodes_minutes_update();

-- It would count twice what an account is still owed, and nothing calls it.
DROP FUNCTION recompute_user_watch_minutes(integer);
