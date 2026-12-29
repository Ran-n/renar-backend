/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/29 16:23:06.281526
+ Revised: 	2026/12/30 00:27:32.039287
*/

-- Episodes that got out before their air date, for the accounts that want to know.

ALTER TABLE users ADD COLUMN shows_leaks boolean DEFAULT false NOT NULL;

-- Whoever looks for them asks only about the series of these.
CREATE INDEX ix_users_shows_leaks ON users USING btree (id) WHERE shows_leaks;

-- By the numbers of the episode and not by its row, which a catalogue may take away and give again. It waits for an admin
-- until it is opened or refused. One that was closed after it was open is refused and keeps the moment it was opened.
CREATE TABLE episode_leaks (
    title_id integer NOT NULL,
    season integer NOT NULL,
    episode_number integer NOT NULL,
    first_seen_at timestamp with time zone NOT NULL,
    opened_at timestamp with time zone,
    refused_at timestamp with time zone,
    -- The admin who opened or refused it. None when the server did, and when that account is gone.
    decided_by integer,
    CONSTRAINT episode_leaks_pkey PRIMARY KEY (title_id, season, episode_number),
    CONSTRAINT episode_leaks_title_id_fkey FOREIGN KEY (title_id) REFERENCES titles(id) ON DELETE CASCADE,
    CONSTRAINT episode_leaks_decided_by_fkey FOREIGN KEY (decided_by) REFERENCES users(id) ON DELETE SET NULL
);

-- Whether only a leak has these entries looked at: that dates none of them.
ALTER TABLE unsettled_titles ADD COLUMN by_leak boolean DEFAULT false NOT NULL;

-- The accounts that chose to see leaks, or not to any more: their entries of series with one are still to be looked at.
CREATE TABLE unsettled_accounts (
    user_id integer NOT NULL,
    CONSTRAINT unsettled_accounts_pkey PRIMARY KEY (user_id),
    CONSTRAINT unsettled_accounts_user_id_fkey FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE
);

-- What of a title hasn't aired yet is asked for each entry that somebody else sees. The index can be made
-- before the update. One that failed halfway is made again here.
DO $$
DECLARE
    broken name;
BEGIN
    FOR broken IN SELECT c.relname FROM pg_index i JOIN pg_class c ON c.oid = i.indexrelid
            JOIN pg_namespace n ON n.oid = c.relnamespace
        WHERE NOT i.indisvalid AND n.nspname = current_schema() AND c.relname IN ('ix_episodes_title_id_air_date')
    LOOP
        EXECUTE format('DROP INDEX %I', broken);
    END LOOP;
END
$$;

CREATE INDEX IF NOT EXISTS ix_episodes_title_id_air_date ON episodes USING btree (title_id, air_date);

-- What others go on seeing of an entry with a watch of an episode that hasn't aired: the status, how many of its watches they
-- knew of then, and when it was changed. That date is for as long as the entry itself has the one in `updated_at`: whatever
-- dates it later is theirs to know. The line counts while one of the marks up to `last_mark` is of such an episode, whatever
-- becomes of its day.
CREATE TABLE early_statuses (
    media_item_id integer NOT NULL,
    status watchstatus NOT NULL,
    watched integer NOT NULL,
    changed_at timestamp with time zone NOT NULL,
    updated_at timestamp with time zone NOT NULL,
    last_mark integer NOT NULL,
    CONSTRAINT early_statuses_pkey PRIMARY KEY (media_item_id),
    CONSTRAINT early_statuses_media_item_id_fkey FOREIGN KEY (media_item_id) REFERENCES media_items(id) ON DELETE CASCADE
);

CREATE INDEX ix_episode_leaks_decided_by ON episode_leaks USING btree (decided_by) WHERE decided_by IS NOT NULL;

-- What is worked out from these titles' episodes is worked out again. _note_episode_days (0006_badge_dues) passes over an
-- episode that is still to come, which is all that a leak is about. The counts come before the facts, as in the triggers
-- of the episodes (0020_badge_ladder and then 0006_badge_dues), so that a leak and a season that is written wait for each
-- other in one order.
CREATE FUNCTION _note_leaks(p_titles integer[]) RETURNS void
    LANGUAGE plpgsql
    AS $$
BEGIN
    IF p_titles IS NULL THEN
        RETURN;
    END IF;
    PERFORM FROM title_episode_counts WHERE title_id = ANY(p_titles) ORDER BY title_id FOR NO KEY UPDATE;
    UPDATE title_episode_counts SET changes = changes + 1 WHERE title_id = ANY(p_titles);
    INSERT INTO title_fact_changes (title_id, changed_at)
    SELECT id, clock_timestamp() FROM titles WHERE id = ANY(p_titles) ORDER BY id
    ON CONFLICT (title_id) DO UPDATE SET changed_at = excluded.changed_at;
END;
$$;

CREATE FUNCTION trg_episode_leaks_insert() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    PERFORM _note_leaks(array_agg(DISTINCT title_id)) FROM new_leaks WHERE opened_at IS NOT NULL;
    RETURN NULL;
END;
$$;

CREATE FUNCTION trg_episode_leaks_delete() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    PERFORM _note_leaks(array_agg(DISTINCT title_id)) FROM old_leaks WHERE opened_at IS NOT NULL;
    RETURN NULL;
END;
$$;

-- What is in one of the two and not in the other, as for the days of episodes. One that only waits says nothing.
CREATE FUNCTION trg_episode_leaks_update() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    PERFORM _note_leaks(array_agg(DISTINCT changed.title_id))
    FROM (
        SELECT title_id FROM (
            SELECT title_id, season, episode_number, opened_at, refused_at IS NULL, -1 FROM old_leaks
            UNION ALL SELECT title_id, season, episode_number, opened_at, refused_at IS NULL, 1 FROM new_leaks
        ) AS side (title_id, season, number, opened_at, is_open, sign)
        WHERE opened_at IS NOT NULL
        GROUP BY title_id, season, number, opened_at, is_open HAVING sum(sign) <> 0
    ) AS changed;
    RETURN NULL;
END;
$$;

CREATE TRIGGER episode_leaks_insert AFTER INSERT ON episode_leaks REFERENCING NEW TABLE AS new_leaks
    FOR EACH STATEMENT EXECUTE FUNCTION trg_episode_leaks_insert();

CREATE TRIGGER episode_leaks_delete AFTER DELETE ON episode_leaks REFERENCING OLD TABLE AS old_leaks
    FOR EACH STATEMENT EXECUTE FUNCTION trg_episode_leaks_delete();

CREATE TRIGGER episode_leaks_update AFTER UPDATE ON episode_leaks
    REFERENCING OLD TABLE AS old_leaks NEW TABLE AS new_leaks
    FOR EACH STATEMENT EXECUTE FUNCTION trg_episode_leaks_update();
