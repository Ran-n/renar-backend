/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/28 00:59:30.953925
+ Revised: 	2026/12/28 04:41:27.321639
*/

-- How many follow each account and how many it follows, suspended ones left out, as a profile shows them: counting them at
-- each view read every follower.
CREATE TABLE follow_counts (
    user_id integer NOT NULL,
    followers integer NOT NULL,
    following integer NOT NULL,
    CONSTRAINT follow_counts_pkey PRIMARY KEY (user_id),
    CONSTRAINT follow_counts_user_id_fkey FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE
);

INSERT INTO follow_counts (user_id, followers, following)
SELECT side.user_id, sum(side.follower), sum(side.followed)
FROM follows JOIN users AS one ON one.id = follower_id JOIN users AS other ON other.id = followed_id
CROSS JOIN LATERAL (VALUES (followed_id, (NOT one.banned)::integer, 0), (follower_id, 0, (NOT other.banned)::integer))
    AS side (user_id, follower, followed)
GROUP BY side.user_id;

-- A follow is counted by whether the two are suspended, and a suspension by who follows whom. Whoever changes follows
-- holds this lock with the others who do, and a suspension holds it alone: neither misses what the other is doing.
CREATE FUNCTION _follow_counts_lock() RETURNS bigint
    LANGUAGE sql STABLE
    AS $$ SELECT hashtextextended('follow_counts ' || current_schema()::text, 0); $$;

-- The accounts are taken by number, here and below.
CREATE FUNCTION _count_follows(p_by integer[], p_of integer[], p_sign integer) RETURNS void
    LANGUAGE plpgsql
    AS $$
BEGIN
    IF p_by IS NULL THEN
        RETURN;
    END IF;
    PERFORM pg_advisory_xact_lock_shared(_follow_counts_lock());
    INSERT INTO follow_counts (user_id, followers, following)
    SELECT side.user_id, p_sign * sum(side.follower), p_sign * sum(side.followed)
    FROM unnest(p_by, p_of) AS given (follower_id, followed_id)
    JOIN users AS one ON one.id = follower_id JOIN users AS other ON other.id = followed_id
    CROSS JOIN LATERAL (VALUES (followed_id, (NOT one.banned)::integer, 0), (follower_id, 0, (NOT other.banned)::integer))
        AS side (user_id, follower, followed)
    GROUP BY side.user_id HAVING sum(side.follower + side.followed) <> 0 ORDER BY side.user_id
    ON CONFLICT (user_id) DO UPDATE SET followers = follow_counts.followers + excluded.followers,
        following = follow_counts.following + excluded.following;
END;
$$;

CREATE FUNCTION trg_follows_insert() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    PERFORM _count_follows(array_agg(follower_id), array_agg(followed_id), 1) FROM new_follows;
    RETURN NULL;
END;
$$;

CREATE FUNCTION trg_follows_delete() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    PERFORM _count_follows(array_agg(follower_id), array_agg(followed_id), -1) FROM old_follows;
    RETURN NULL;
END;
$$;

CREATE FUNCTION trg_users_follows_banned() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
DECLARE
    change integer := CASE WHEN NEW.banned THEN -1 ELSE 1 END;
BEGIN
    PERFORM pg_advisory_xact_lock(_follow_counts_lock());
    INSERT INTO follow_counts (user_id, followers, following)
    SELECT side.user_id, sum(side.follower), sum(side.followed)
    FROM (
        SELECT followed_id, change, 0 FROM follows WHERE follower_id = NEW.id
        UNION ALL
        SELECT follower_id, 0, change FROM follows WHERE followed_id = NEW.id
    ) AS side (user_id, follower, followed)
    GROUP BY side.user_id ORDER BY side.user_id
    ON CONFLICT (user_id) DO UPDATE SET followers = follow_counts.followers + excluded.followers,
        following = follow_counts.following + excluded.following;
    RETURN NULL;
END;
$$;

CREATE TRIGGER follows_insert AFTER INSERT ON follows REFERENCING NEW TABLE AS new_follows
    FOR EACH STATEMENT EXECUTE FUNCTION trg_follows_insert();
CREATE TRIGGER follows_delete AFTER DELETE ON follows REFERENCING OLD TABLE AS old_follows
    FOR EACH STATEMENT EXECUTE FUNCTION trg_follows_delete();
CREATE TRIGGER users_follows_banned AFTER UPDATE ON users FOR EACH ROW WHEN (old.banned IS DISTINCT FROM new.banned)
    EXECUTE FUNCTION trg_users_follows_banned();

-- One made beforehand that failed halfway is still there under its name, and answers nothing: it goes first.
DO $$
DECLARE
    broken name;
BEGIN
    FOR broken IN SELECT c.relname FROM pg_index i JOIN pg_class c ON c.oid = i.indexrelid
            JOIN pg_namespace n ON n.oid = c.relnamespace
        WHERE NOT i.indisvalid AND n.nspname = current_schema() AND c.relname IN ('ix_follows_followed_id_created_at', 'ix_follows_follower_id_created_at', 'ix_comments_created_at')
    LOOP
        EXECUTE format('DROP INDEX %I', broken);
    END LOOP;
END
$$;

-- The lists of both, the newest first: a page of them, not all to be sorted.
CREATE INDEX IF NOT EXISTS ix_follows_followed_id_created_at ON follows USING btree (followed_id, created_at, id);
CREATE INDEX IF NOT EXISTS ix_follows_follower_id_created_at ON follows USING btree (follower_id, created_at, id);
DROP INDEX IF EXISTS ix_follows_followed_id;

-- The newest comments, for the panel's list of them. A placeholder is nobody's.
CREATE INDEX IF NOT EXISTS ix_comments_created_at ON comments USING btree (created_at, id) WHERE user_id IS NOT NULL;
