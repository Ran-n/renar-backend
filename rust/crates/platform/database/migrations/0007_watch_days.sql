/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/27 17:37:17.408797
+ Revised: 	2026/12/27 21:29:40.453570
*/

-- What somebody watched in some days, for the calendar of the streak, the diary and the badges: with the entry alone, a month
-- of last year read everything ever watched of each of them. The index of watch_events replaces the one of the entry alone;
-- episode_watches had none, only the unique one of its episodes.
-- One made beforehand that failed halfway is still there under its name, and answers nothing: it goes first.
DO $$
DECLARE
    broken name;
BEGIN
    FOR broken IN SELECT c.relname FROM pg_index i JOIN pg_class c ON c.oid = i.indexrelid
            JOIN pg_namespace n ON n.oid = c.relnamespace
        WHERE NOT i.indisvalid AND n.nspname = current_schema() AND c.relname IN ('ix_watch_events_media_item_id_watched_at', 'ix_episode_watches_media_item_id_watched_at')
    LOOP
        EXECUTE format('DROP INDEX %I', broken);
    END LOOP;
END
$$;

CREATE INDEX IF NOT EXISTS ix_watch_events_media_item_id_watched_at ON watch_events USING btree (media_item_id, watched_at);
DROP INDEX IF EXISTS ix_watch_events_media_item_id;
CREATE INDEX IF NOT EXISTS ix_episode_watches_media_item_id_watched_at ON episode_watches
    USING btree (media_item_id, watched_at);

-- An entry says when it was last watched, which leaves out those not touched since a day. Imports wrote that down only for
-- what is in progress or finished, so the others get it here. A planned film or book may have an event that is only a grade.
UPDATE media_items SET last_watched_at = watched.latest
FROM (SELECT id, greatest(
        (SELECT max(watched_at) FROM episode_watches WHERE media_item_id = mine.id),
        (SELECT max(watched_at) FROM watch_events WHERE media_item_id = mine.id AND mine.status <> 'want_to_watch')) AS latest
    FROM media_items AS mine WHERE status NOT IN ('watching', 'completed')) AS watched
WHERE media_items.id = watched.id AND watched.latest > coalesce(media_items.last_watched_at, 'epoch'::timestamptz);
