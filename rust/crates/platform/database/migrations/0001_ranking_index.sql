/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/27 16:46:00.319722
+ Revised: 	2026/12/27 18:04:52.015370
*/

-- The place in the ranking counts only confirmed accounts that aren't banned, so an index of those alone answers it
-- without reading the accounts themselves.
-- Where there are millions of accounts it can be made beforehand, while the server runs: "To change the schema" in
-- docs/rust-server.md.
CREATE INDEX IF NOT EXISTS ix_users_ranking ON users USING btree (total_watch_minutes, created_at)
    WHERE email_confirmed AND NOT banned;

DROP INDEX IF EXISTS ix_users_total_watch_minutes;
