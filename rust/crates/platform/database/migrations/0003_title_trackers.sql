/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/27 16:46:00.424435
+ Revised: 	2026/12/28 04:41:27.092864
*/

-- How many people have each title, counted as entries come and go. An entry notes that number when it is made, and counting
-- them each time took longer the more there were, with the title locked.
CREATE TABLE title_trackers (
    title_id integer NOT NULL,
    trackers integer NOT NULL,
    CONSTRAINT title_trackers_pkey PRIMARY KEY (title_id),
    CONSTRAINT ck_title_trackers CHECK ((trackers >= 0)),
    CONSTRAINT title_trackers_title_id_fkey FOREIGN KEY (title_id) REFERENCES titles(id) ON DELETE CASCADE
);

INSERT INTO title_trackers (title_id, trackers)
    SELECT title_id, count(*) FROM media_items GROUP BY title_id;

-- The titles most people have, for when the film catalogue is away.
CREATE INDEX ix_title_trackers_trackers ON title_trackers USING btree (trackers, title_id);

-- Every one of these takes the titles in order, so two that change the same ones wait instead of blocking each other.
CREATE FUNCTION trg_title_trackers_insert() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    INSERT INTO title_trackers (title_id, trackers)
    SELECT title_id, count(*) FROM new_entries GROUP BY title_id ORDER BY title_id
    ON CONFLICT (title_id) DO UPDATE SET trackers = title_trackers.trackers + excluded.trackers;
    RETURN NULL;
END;
$$;

CREATE FUNCTION trg_title_trackers_delete() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    PERFORM FROM title_trackers WHERE title_id IN (SELECT title_id FROM old_entries)
        ORDER BY title_id FOR NO KEY UPDATE;
    UPDATE title_trackers SET trackers = title_trackers.trackers - gone.count
    FROM (SELECT title_id, count(*) FROM old_entries GROUP BY title_id) AS gone
    WHERE title_trackers.title_id = gone.title_id;
    RETURN NULL;
END;
$$;

-- An entry moves to another title when it is linked to it, or when two titles are joined.
CREATE FUNCTION trg_title_trackers_move() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
DECLARE
    moved integer[];
    changes integer[];
BEGIN
    -- Not a join of the two: its plan is kept, and one made for a single row takes very long for fifty thousand.
    SELECT array_agg(title_id ORDER BY title_id), array_agg(change ORDER BY title_id) INTO moved, changes
    FROM (
        SELECT sides.title_id, sum(sides.change)::integer AS change
        FROM (SELECT title_id, -1 FROM old_entries UNION ALL SELECT title_id, 1 FROM new_entries)
            AS sides (title_id, change)
        GROUP BY sides.title_id HAVING sum(sides.change) <> 0
    ) AS totals;
    IF moved IS NULL THEN
        RETURN NULL;
    END IF;
    INSERT INTO title_trackers (title_id, trackers)
    SELECT title_id, 0 FROM unnest(moved) AS given (title_id) ORDER BY title_id
    ON CONFLICT (title_id) DO UPDATE SET trackers = title_trackers.trackers;
    UPDATE title_trackers SET trackers = title_trackers.trackers + given.change
    FROM unnest(moved, changes) AS given (title_id, change)
    WHERE title_trackers.title_id = given.title_id;
    RETURN NULL;
END;
$$;

CREATE TRIGGER media_items_trackers_insert AFTER INSERT ON media_items REFERENCING NEW TABLE AS new_entries
    FOR EACH STATEMENT EXECUTE FUNCTION trg_title_trackers_insert();

CREATE TRIGGER media_items_trackers_delete AFTER DELETE ON media_items REFERENCING OLD TABLE AS old_entries
    FOR EACH STATEMENT EXECUTE FUNCTION trg_title_trackers_delete();

CREATE TRIGGER media_items_trackers_move AFTER UPDATE ON media_items
    REFERENCING OLD TABLE AS old_entries NEW TABLE AS new_entries
    FOR EACH STATEMENT EXECUTE FUNCTION trg_title_trackers_move();
