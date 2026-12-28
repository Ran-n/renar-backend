/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/28 00:59:34.703405
+ Revised: 	2026/12/28 08:29:12.558132
*/

-- What the periodic tasks have done already or still have to do, so that they don't look for it in everything there is.

-- The episodes the owner of an entry was told of. The notice alone doesn't say so: its owner may delete it, and was then
-- told again with every check. Forgotten once no check would tell of the episode any more.
CREATE TABLE told_episodes (
    media_item_id integer NOT NULL,
    season integer NOT NULL,
    episode integer NOT NULL,
    told_at timestamp with time zone DEFAULT now() NOT NULL,
    CONSTRAINT told_episodes_pkey PRIMARY KEY (media_item_id, season, episode),
    CONSTRAINT told_episodes_media_item_id_fkey FOREIGN KEY (media_item_id) REFERENCES media_items(id) ON DELETE CASCADE
);

CREATE INDEX ix_told_episodes_told_at ON told_episodes USING btree (told_at);

INSERT INTO told_episodes (media_item_id, season, episode, told_at)
SELECT media_item_id, season, episode, max(created_at) FROM notifications
WHERE kind = 'new_episode' AND media_item_id IS NOT NULL AND season IS NOT NULL AND episode IS NOT NULL
    AND created_at > now() - interval '30 days'
GROUP BY media_item_id, season, episode;

-- The titles whose episodes aren't those of the catalogue whose number they have: they were TheTVDB's alone when their
-- episodes were stored. Those stand in until every season of the film catalogue is there, and then they go.
-- `tried_at` is when that catalogue was last asked for all of them and didn't give all.
CREATE TABLE borrowed_episodes (
    title_id integer NOT NULL,
    tried_at timestamp with time zone,
    CONSTRAINT borrowed_episodes_pkey PRIMARY KEY (title_id),
    CONSTRAINT borrowed_episodes_title_id_fkey FOREIGN KEY (title_id) REFERENCES titles(id) ON DELETE CASCADE
);

-- What the film catalogue told of a season was always kept beside its episodes, so a season without that is TheTVDB's.
-- It doesn't hold the other way round: 0.34.0 kept it also when somebody only opened a season's page. A series of which
-- every season was opened so isn't found here. It keeps TheTVDB's list, as it did until now, and a season gets the other
-- catalogue's when it is asked for again. Nobody loses anything they watched.
INSERT INTO borrowed_episodes (title_id)
SELECT DISTINCT episodes.title_id FROM episodes JOIN titles ON titles.id = title_id
WHERE tmdb_id IS NOT NULL AND NOT EXISTS (SELECT FROM tmdb_cache AS told WHERE told.title_id = episodes.title_id
    AND told.kind = 'season' AND told.season = episodes.season AND told.language = 'en');

-- The books whose edition nobody looked for yet. Among the entries they can't be told from films, which have none either.
CREATE TABLE unguessed_books (
    media_item_id integer NOT NULL,
    CONSTRAINT unguessed_books_pkey PRIMARY KEY (media_item_id),
    CONSTRAINT unguessed_books_media_item_id_fkey FOREIGN KEY (media_item_id) REFERENCES media_items(id) ON DELETE CASCADE
);

INSERT INTO unguessed_books (media_item_id)
SELECT media_items.id FROM titles JOIN media_items ON title_id = titles.id
WHERE media_type = 'book' AND edition_id IS NULL AND edition_source IS NULL;

CREATE FUNCTION trg_media_items_unguessed() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    IF NEW.edition_id IS NULL AND NEW.edition_source IS NULL
            AND EXISTS (SELECT FROM titles WHERE id = NEW.title_id AND media_type = 'book') THEN
        INSERT INTO unguessed_books (media_item_id) VALUES (NEW.id) ON CONFLICT DO NOTHING;
    ELSE
        DELETE FROM unguessed_books WHERE media_item_id = NEW.id;
    END IF;
    RETURN NULL;
END;
$$;

CREATE TRIGGER media_items_unguessed_insert AFTER INSERT ON media_items
    FOR EACH ROW WHEN (new.edition_id IS NULL AND new.edition_source IS NULL)
    EXECUTE FUNCTION trg_media_items_unguessed();
CREATE TRIGGER media_items_unguessed_update AFTER UPDATE OF title_id, edition_id, edition_source ON media_items
    FOR EACH ROW WHEN ((old.title_id, old.edition_id, old.edition_source)
        IS DISTINCT FROM (new.title_id, new.edition_id, new.edition_source))
    EXECUTE FUNCTION trg_media_items_unguessed();

-- How often each route was called, by anyone, and by how many: the sum of what each account called.
CREATE TABLE endpoint_totals (
    method character varying(10) NOT NULL,
    path character varying(200) NOT NULL,
    count bigint NOT NULL,
    callers bigint NOT NULL,
    CONSTRAINT endpoint_totals_pkey PRIMARY KEY (method, path)
);

INSERT INTO endpoint_totals (method, path, count, callers)
SELECT method, path, sum(count), count(*) FROM endpoint_stats GROUP BY method, path;

CREATE FUNCTION trg_endpoint_stats_insert() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    INSERT INTO endpoint_totals (method, path, count, callers)
    SELECT method, path, sum(count), count(*) FROM new_stats GROUP BY method, path ORDER BY method, path
    ON CONFLICT (method, path) DO UPDATE SET count = endpoint_totals.count + excluded.count,
        callers = endpoint_totals.callers + excluded.callers;
    RETURN NULL;
END;
$$;

CREATE FUNCTION trg_endpoint_stats_update() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    INSERT INTO endpoint_totals (method, path, count, callers)
    SELECT method, path, sum(change), sum(caller) FROM (
        SELECT method, path, -count, -1 FROM old_stats UNION ALL SELECT method, path, count, 1 FROM new_stats
    ) AS side (method, path, change, caller)
    GROUP BY method, path HAVING sum(change) <> 0 OR sum(caller) <> 0 ORDER BY method, path
    ON CONFLICT (method, path) DO UPDATE SET count = endpoint_totals.count + excluded.count,
        callers = endpoint_totals.callers + excluded.callers;
    RETURN NULL;
END;
$$;

CREATE FUNCTION trg_endpoint_stats_delete() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    INSERT INTO endpoint_totals (method, path, count, callers)
    SELECT method, path, -sum(count), -count(*) FROM old_stats GROUP BY method, path ORDER BY method, path
    ON CONFLICT (method, path) DO UPDATE SET count = endpoint_totals.count + excluded.count,
        callers = endpoint_totals.callers + excluded.callers;
    -- A route that nobody is left to have called is none.
    DELETE FROM endpoint_totals WHERE callers = 0;
    RETURN NULL;
END;
$$;

CREATE TRIGGER endpoint_stats_insert AFTER INSERT ON endpoint_stats REFERENCING NEW TABLE AS new_stats
    FOR EACH STATEMENT EXECUTE FUNCTION trg_endpoint_stats_insert();
CREATE TRIGGER endpoint_stats_update AFTER UPDATE ON endpoint_stats
    REFERENCING OLD TABLE AS old_stats NEW TABLE AS new_stats
    FOR EACH STATEMENT EXECUTE FUNCTION trg_endpoint_stats_update();
CREATE TRIGGER endpoint_stats_delete AFTER DELETE ON endpoint_stats REFERENCING OLD TABLE AS old_stats
    FOR EACH STATEMENT EXECUTE FUNCTION trg_endpoint_stats_delete();
