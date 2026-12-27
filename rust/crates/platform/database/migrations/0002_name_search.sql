/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/27 16:46:00.377939
+ Revised: 	2026/12/27 21:29:40.248533
*/

-- Finding accounts by a part of their name: by the groups of three letters in it, or in the order the answer has, whichever
-- reads less.
-- One made beforehand that failed halfway is still there under its name, and answers nothing: it goes first.
DO $$
DECLARE
    broken name;
BEGIN
    FOR broken IN SELECT c.relname FROM pg_index i JOIN pg_class c ON c.oid = i.indexrelid
            JOIN pg_namespace n ON n.oid = c.relnamespace
        WHERE NOT i.indisvalid AND n.nspname = current_schema() AND c.relname IN ('ix_users_username_parts', 'ix_users_shortest_name')
    LOOP
        EXECUTE format('DROP INDEX %I', broken);
    END LOOP;
END
$$;

-- An extension is there once per database, whatever the schema. Its operators are named with the schema it is in, which
-- needn't be the server's own.
DO $$
DECLARE
    place text;
BEGIN
    -- Two databases' worth of tables in two schemas could make it at once.
    PERFORM pg_advisory_xact_lock(hashtextextended('pg_trgm', 0));
    IF NOT EXISTS (SELECT FROM pg_extension WHERE extname = 'pg_trgm') THEN
        BEGIN
            CREATE EXTENSION pg_trgm WITH SCHEMA public;
        EXCEPTION WHEN insufficient_privilege OR undefined_file OR feature_not_supported OR invalid_schema_name THEN
            -- What to do comes first: the log keeps only the start of a message.
            RAISE EXCEPTION 'run CREATE EXTENSION pg_trgm in the database % as an administrator of PostgreSQL, with its contrib package installed: % can''t (%)',
                current_database(), current_user, SQLERRM;
        END;
    END IF;
    SELECT n.nspname INTO place FROM pg_extension e JOIN pg_namespace n ON n.oid = e.extnamespace
        WHERE e.extname = 'pg_trgm';
    EXECUTE format('CREATE INDEX IF NOT EXISTS ix_users_username_parts ON users USING gin (username %I.gin_trgm_ops)', place);
END
$$;

-- It holds the name too: two letters that hardly any name has are looked for in the index alone, never in a million rows.
CREATE INDEX IF NOT EXISTS ix_users_shortest_name ON users USING btree (length(username), username_key, id) INCLUDE (username);
