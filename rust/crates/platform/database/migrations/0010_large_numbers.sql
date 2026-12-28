/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/28 00:59:23.432865
+ Revised: 	2026/12/28 00:59:23.432865
*/

-- Numbers that would run out: a whole number of four bytes ends at 2,147 million, and then nothing more is written.

-- These took a number for every row they were offered, also for the ones that were there. What tells a row apart is what
-- it counts.
ALTER TABLE endpoint_stats DROP COLUMN id, ALTER COLUMN count TYPE bigint;
ALTER TABLE request_days DROP COLUMN id;
ALTER TABLE episode_rating_aggregates DROP COLUMN id;

-- What people watch: a row for every episode each of them sees.
ALTER TABLE episode_watches ALTER COLUMN id TYPE bigint;
ALTER SEQUENCE episode_watches_id_seq AS bigint;
ALTER TABLE watch_events ALTER COLUMN id TYPE bigint;
ALTER SEQUENCE watch_events_id_seq AS bigint;
ALTER TABLE status_changes ALTER COLUMN id TYPE bigint;
ALTER SEQUENCE status_changes_id_seq AS bigint;

-- Each has a unique index that begins with the same column.
DROP INDEX ix_review_whitelist_user_id;
DROP INDEX ix_moderation_decision_reporters_decision_id;
