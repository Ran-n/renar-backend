/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/27 16:46:00.319722
+ Revised: 	2026/12/27 21:29:40.168893
*/

-- The place in the ranking counts only confirmed accounts that aren't banned, so an index of those alone answers it
-- without reading the accounts themselves.
-- Where there are millions of accounts it can be made beforehand, while the server runs: "To change the schema" in
-- docs/rust-server.md.
-- One made beforehand that failed halfway is still there under its name, and answers nothing: it goes first.
DO $$
DECLARE
    broken name;
BEGIN
    FOR broken IN SELECT c.relname FROM pg_index i JOIN pg_class c ON c.oid = i.indexrelid
            JOIN pg_namespace n ON n.oid = c.relnamespace
        WHERE NOT i.indisvalid AND n.nspname = current_schema() AND c.relname IN ('ix_users_ranking')
    LOOP
        EXECUTE format('DROP INDEX %I', broken);
    END LOOP;
END
$$;

CREATE INDEX IF NOT EXISTS ix_users_ranking ON users USING btree (total_watch_minutes, created_at)
    WHERE email_confirmed AND NOT banned;

DROP INDEX IF EXISTS ix_users_total_watch_minutes;
