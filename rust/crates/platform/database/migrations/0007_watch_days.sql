/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/27 17:37:17.408797
+ Revised: 	2026/12/27 18:04:52.648197
*/

-- What somebody watched in some days, for the calendar of the streak, the diary and the badges: with the entry alone, a month
-- of last year read everything ever watched of each of them. The index of watch_events replaces the one of the entry alone;
-- episode_watches had none, only the unique one of its episodes.
CREATE INDEX IF NOT EXISTS ix_watch_events_media_item_id_watched_at ON watch_events USING btree (media_item_id, watched_at);
DROP INDEX IF EXISTS ix_watch_events_media_item_id;
CREATE INDEX IF NOT EXISTS ix_episode_watches_media_item_id_watched_at ON episode_watches
    USING btree (media_item_id, watched_at);
