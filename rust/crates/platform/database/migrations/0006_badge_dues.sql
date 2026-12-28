/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/27 16:46:00.633480
+ Revised: 	2026/12/28 00:57:41.982930
*/

-- Working out badges from what is new. A tapped watch leaves its owner a line here in its own transaction, so a server that
-- stops before it looked at the watch finds the line later.

-- Whose badges have to be looked at: for the watches from this event on, or for the whole history.
CREATE TABLE badge_dues (
    user_id integer NOT NULL,
    first_event bigint,
    since timestamp with time zone DEFAULT clock_timestamp() NOT NULL,
    CONSTRAINT badge_dues_pkey PRIMARY KEY (user_id),
    CONSTRAINT badge_dues_user_id_fkey FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE
);

-- When an account's badges were last worked out, and from when on only its whole history will do: a year ends, or a watch
-- dated in the future begins to count.
CREATE TABLE badge_evaluations (
    user_id integer NOT NULL,
    evaluated_at timestamp with time zone NOT NULL,
    whole_from timestamp with time zone NOT NULL,
    CONSTRAINT badge_evaluations_pkey PRIMARY KEY (user_id),
    CONSTRAINT badge_evaluations_user_id_fkey FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE
);

-- When a catalogue last changed something of a title that badges depend on: that its show ended, or the day of an episode
-- that somebody may have seen.
CREATE TABLE title_fact_changes (
    title_id integer NOT NULL,
    changed_at timestamp with time zone NOT NULL,
    CONSTRAINT title_fact_changes_pkey PRIMARY KEY (title_id),
    CONSTRAINT title_fact_changes_title_id_fkey FOREIGN KEY (title_id) REFERENCES titles(id) ON DELETE CASCADE
);

CREATE INDEX ix_title_fact_changes_changed_at ON title_fact_changes USING btree (changed_at);

-- Each of these holds the accounts before their lines here, in order. Everything else that writes both does so too: the minutes
-- watched are added to the account, and whoever works out badges holds it first. The other way round, two could wait for each
-- other for good.
CREATE FUNCTION trg_watch_events_due_insert() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    PERFORM FROM users WHERE id IN (SELECT mi.user_id FROM new_events w JOIN media_items mi ON mi.id = w.media_item_id
            WHERE w.date_origin = 'marked')
        ORDER BY id FOR NO KEY UPDATE;
    INSERT INTO badge_dues (user_id, first_event)
    SELECT mi.user_id, min(w.id) FROM new_events w JOIN media_items mi ON mi.id = w.media_item_id
    WHERE w.date_origin = 'marked' GROUP BY mi.user_id ORDER BY mi.user_id
    ON CONFLICT (user_id) DO UPDATE SET first_event = CASE
        WHEN badge_dues.first_event IS NOT NULL THEN least(badge_dues.first_event, excluded.first_event) END;
    RETURN NULL;
END;
$$;

CREATE FUNCTION trg_watch_events_due_delete() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    PERFORM FROM users WHERE id IN (SELECT mi.user_id FROM old_events w JOIN media_items mi ON mi.id = w.media_item_id
            WHERE w.date_origin = 'marked')
        ORDER BY id FOR NO KEY UPDATE;
    INSERT INTO badge_dues (user_id)
    SELECT DISTINCT mi.user_id FROM old_events w JOIN media_items mi ON mi.id = w.media_item_id
    WHERE w.date_origin = 'marked' ORDER BY mi.user_id
    ON CONFLICT (user_id) DO UPDATE SET first_event = NULL;
    RETURN NULL;
END;
$$;

-- A watch that was dated otherwise, or that is now of another entry.
CREATE FUNCTION trg_watch_events_due_change() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    PERFORM FROM users WHERE id IN (SELECT user_id FROM media_items WHERE id IN (OLD.media_item_id, NEW.media_item_id))
        ORDER BY id FOR NO KEY UPDATE;
    INSERT INTO badge_dues (user_id)
    SELECT DISTINCT user_id FROM media_items WHERE id IN (OLD.media_item_id, NEW.media_item_id) ORDER BY user_id
    ON CONFLICT (user_id) DO UPDATE SET first_event = NULL;
    RETURN NULL;
END;
$$;

-- An entry whose watches are now of another title.
CREATE FUNCTION trg_media_items_due_move() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    IF EXISTS (SELECT FROM watch_events WHERE media_item_id = NEW.id AND date_origin = 'marked') THEN
        PERFORM FROM users WHERE id = NEW.user_id FOR NO KEY UPDATE;
        INSERT INTO badge_dues (user_id) VALUES (NEW.user_id)
        ON CONFLICT (user_id) DO UPDATE SET first_event = NULL;
    END IF;
    RETURN NULL;
END;
$$;

CREATE FUNCTION trg_titles_fact_change() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    INSERT INTO title_fact_changes (title_id, changed_at) VALUES (NEW.id, clock_timestamp())
    ON CONFLICT (title_id) DO UPDATE SET changed_at = excluded.changed_at;
    RETURN NULL;
END;
$$;

-- An episode that is still to come can't have been seen as it aired. Of a show that ended it matters all the same: it may be
-- the last one now.
CREATE FUNCTION _note_episode_days(p_titles integer[], p_days date[]) RETURNS void
    LANGUAGE sql
    AS $$
    INSERT INTO title_fact_changes (title_id, changed_at)
    SELECT id, clock_timestamp()
    FROM (SELECT DISTINCT t.id FROM unnest(p_titles, p_days) AS given (title_id, day)
            JOIN titles t ON t.id = given.title_id
        WHERE given.day <= current_date + 2 OR t.show_status IN ('Ended', 'Canceled')) AS changed
    ORDER BY id
    ON CONFLICT (title_id) DO UPDATE SET changed_at = excluded.changed_at;
$$;

CREATE FUNCTION trg_episodes_days_insert() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    PERFORM _note_episode_days(array_agg(title_id), array_agg(air_date)) FROM new_episodes WHERE air_date IS NOT NULL;
    RETURN NULL;
END;
$$;

CREATE FUNCTION trg_episodes_days_delete() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    PERFORM _note_episode_days(array_agg(title_id), array_agg(air_date)) FROM old_episodes WHERE air_date IS NOT NULL;
    RETURN NULL;
END;
$$;

CREATE FUNCTION trg_episodes_days_update() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    -- What is in one of the two and not in the other. Not a join of them: its plan is kept, and may be one for a single row.
    PERFORM _note_episode_days(array_agg(changed.title_id), array_agg(changed.air_date))
    FROM (
        SELECT title_id, air_date FROM (
            SELECT title_id, season, episode_number, air_date, -1 FROM old_episodes
            UNION ALL SELECT title_id, season, episode_number, air_date, 1 FROM new_episodes
        ) AS side (title_id, season, number, air_date, sign)
        WHERE air_date IS NOT NULL GROUP BY title_id, season, number, air_date HAVING sum(sign) <> 0
    ) AS changed;
    RETURN NULL;
END;
$$;

CREATE TRIGGER watch_events_due_insert AFTER INSERT ON watch_events REFERENCING NEW TABLE AS new_events
    FOR EACH STATEMENT EXECUTE FUNCTION trg_watch_events_due_insert();

CREATE TRIGGER watch_events_due_delete AFTER DELETE ON watch_events REFERENCING OLD TABLE AS old_events
    FOR EACH STATEMENT EXECUTE FUNCTION trg_watch_events_due_delete();

CREATE TRIGGER watch_events_due_change AFTER UPDATE ON watch_events
    FOR EACH ROW WHEN ((old.date_origin = 'marked' OR new.date_origin = 'marked')
        AND (old.media_item_id, old.season, old.episode, old.watched_at, old.utc_offset_minutes, old.date_origin)
            IS DISTINCT FROM
            (new.media_item_id, new.season, new.episode, new.watched_at, new.utc_offset_minutes, new.date_origin))
    EXECUTE FUNCTION trg_watch_events_due_change();

CREATE TRIGGER media_items_due_move AFTER UPDATE OF title_id ON media_items
    FOR EACH ROW WHEN (old.title_id IS DISTINCT FROM new.title_id) EXECUTE FUNCTION trg_media_items_due_move();

CREATE TRIGGER titles_fact_change AFTER UPDATE OF show_status ON titles
    FOR EACH ROW WHEN (old.show_status IS DISTINCT FROM new.show_status) EXECUTE FUNCTION trg_titles_fact_change();

CREATE TRIGGER episodes_days_insert AFTER INSERT ON episodes REFERENCING NEW TABLE AS new_episodes
    FOR EACH STATEMENT EXECUTE FUNCTION trg_episodes_days_insert();

CREATE TRIGGER episodes_days_delete AFTER DELETE ON episodes REFERENCING OLD TABLE AS old_episodes
    FOR EACH STATEMENT EXECUTE FUNCTION trg_episodes_days_delete();

CREATE TRIGGER episodes_days_update AFTER UPDATE ON episodes
    REFERENCING OLD TABLE AS old_episodes NEW TABLE AS new_episodes
    FOR EACH STATEMENT EXECUTE FUNCTION trg_episodes_days_update();
