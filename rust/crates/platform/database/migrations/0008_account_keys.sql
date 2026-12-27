/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/27 20:22:21.227425
+ Revised: 	2026/12/27 21:29:42.591833
*/

-- What makes two accounts the same one: the keys of their names and of their addresses.

-- Names that differ only by spaces are the same name, so a key has none. Here they are taken out of the keys in ASCII, which
-- are nearly all. In any other, a mark that stood after a space now belongs to the letter before it: the server makes those
-- keys right after these statements, by the rule it looks names up with (schema/keys.rs).
CREATE FUNCTION _key_without_spaces(p_key text) RETURNS text
    LANGUAGE sql IMMUTABLE
    AS $$
    SELECT CASE WHEN p_key ~ '[^\u0001-\u007f]' THEN p_key
        ELSE regexp_replace(p_key, '[\u0009-\u000d\u001c-\u0020]', '', 'g') END;
$$;

DO $$
DECLARE
    alike text;
BEGIN
    SELECT string_agg(ids, '; ') INTO alike FROM (
        SELECT string_agg(id::text, ' = ' ORDER BY id) AS ids FROM users
        GROUP BY _key_without_spaces(username_key) HAVING count(*) > 1 ORDER BY min(id) LIMIT 10
    ) AS same;
    IF alike IS NOT NULL THEN
        -- What to do comes first: the log keeps only the start of a message.
        RAISE EXCEPTION 'rename all but one of these accounts with the server you had, their names differ only by spaces: %', alike;
    END IF;
END
$$;

UPDATE released_usernames SET username_key = _key_without_spaces(username_key)
    WHERE username_key <> _key_without_spaces(username_key);

-- The form that no two addresses share. That of an address in ASCII is the address in small letters, whoever writes it. In
-- any other, letters are replaced by those they look like, which the database can't do: the server gives the key with the
-- address, and right after these statements it makes those of the addresses that are here (schema/keys.rs), and then
-- forbids an address without one.
--
-- Both keys are written as one change of the columns, which writes the table anew and builds each index once. As an UPDATE,
-- a million accounts took seven minutes: every row goes into every index by itself.
ALTER TABLE users ADD COLUMN email_key character varying;
ALTER TABLE users
    ALTER COLUMN username_key TYPE character varying USING _key_without_spaces(username_key),
    ALTER COLUMN email_key TYPE character varying USING CASE WHEN email !~ '[^\u0001-\u007f]' THEN lower(email) END;
DROP FUNCTION _key_without_spaces(text);

CREATE FUNCTION trg_users_email_key() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    IF NEW.email !~ '[^\u0001-\u007f]' THEN
        NEW.email_key := lower(NEW.email);
    END IF;
    RETURN NEW;
END;
$$;

CREATE TRIGGER users_email_key BEFORE INSERT OR UPDATE OF email, email_key ON users
    FOR EACH ROW EXECUTE FUNCTION trg_users_email_key();

CREATE UNIQUE INDEX ix_users_email_key ON users USING btree (email_key);

-- Finding accounts by a part of their name however it is spelt, as 0002_name_search does by its letters.
-- One made beforehand that failed halfway is still there under its name, and answers nothing: it goes first.
DO $$
DECLARE
    broken name;
BEGIN
    FOR broken IN SELECT c.relname FROM pg_index i JOIN pg_class c ON c.oid = i.indexrelid
            JOIN pg_namespace n ON n.oid = c.relnamespace
        WHERE NOT i.indisvalid AND n.nspname = current_schema() AND c.relname IN ('ix_users_username_key_parts')
    LOOP
        EXECUTE format('DROP INDEX %I', broken);
    END LOOP;
END
$$;

DO $$
DECLARE
    place text;
BEGIN
    SELECT n.nspname INTO place FROM pg_extension e JOIN pg_namespace n ON n.oid = e.extnamespace
        WHERE e.extname = 'pg_trgm';
    EXECUTE format('CREATE INDEX IF NOT EXISTS ix_users_username_key_parts ON users USING gin (username_key %I.gin_trgm_ops)',
        place);
END
$$;
