/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 13:47:47.179471
+ Revised: 	2026/12/25 14:35:54.052440
*/

CREATE TYPE adaptationmatch AS ENUM (
    'direct',
    'part',
    'whole'
);

CREATE TYPE dateorigin AS ENUM (
    'marked',
    'bulk',
    'edited',
    'imported',
    'assumed'
);

CREATE TYPE editionsource AS ENUM (
    'guess',
    'picked',
    'isbn'
);

CREATE TYPE mailstatus AS ENUM (
    'pending',
    'sent',
    'failed',
    'not_configured',
    'not_needed'
);

CREATE TYPE mediatype AS ENUM (
    'film',
    'tv_show',
    'book'
);

CREATE TYPE moderationaction AS ENUM (
    'comment_removed',
    'review_removed',
    'account_suspended',
    'account_closed',
    'username_reset',
    'review_rights_withdrawn',
    'comment_report_dismissed',
    'review_report_dismissed',
    'profile_report_dismissed'
);

CREATE TYPE moderationreason AS ENUM (
    'illegal_content',
    'no_rights',
    'harassment',
    'hate_or_violence',
    'child_sexual_content',
    'spam',
    'circumvention',
    'scraping',
    'disruption',
    'no_breach',
    'parent_removed'
);

CREATE TYPE personrole AS ENUM (
    'cast',
    'director',
    'creator'
);

CREATE TYPE watchscreen AS ENUM (
    'tv',
    'computer',
    'tablet',
    'phone',
    'cinema'
);

CREATE TYPE watchstatus AS ENUM (
    'want_to_watch',
    'watching',
    'completed',
    'dropped',
    'paused'
);

CREATE FUNCTION _apply_user_ratings(p_user_id integer, p_sign integer) RETURNS void
    LANGUAGE plpgsql
    AS $$
BEGIN
    UPDATE titles t
    SET rating_sum = t.rating_sum + p_sign * a.s,
        rating_count = t.rating_count + p_sign * a.c
    FROM (
        SELECT mi.title_id, SUM(mi.rating) AS s, COUNT(*) AS c
        FROM media_items mi
        WHERE mi.user_id = p_user_id AND mi.rating IS NOT NULL
        GROUP BY mi.title_id
    ) a
    WHERE t.id = a.title_id;

    INSERT INTO episode_rating_aggregates (title_id, season, episode, rating_sum, rating_count)
    SELECT mi.title_id, ew.season, ew.episode, p_sign * SUM(ew.rating), p_sign * COUNT(*)
    FROM episode_watches ew
    JOIN media_items mi ON mi.id = ew.media_item_id
    WHERE mi.user_id = p_user_id AND ew.rating IS NOT NULL
    GROUP BY mi.title_id, ew.season, ew.episode
    ON CONFLICT (title_id, season, episode) DO UPDATE
    SET rating_sum = episode_rating_aggregates.rating_sum + EXCLUDED.rating_sum,
        rating_count = episode_rating_aggregates.rating_count + EXCLUDED.rating_count;
END;
$$;

CREATE FUNCTION _item_corrections(p_item_id integer, p_title_id integer) RETURNS bigint
    LANGUAGE plpgsql
    AS $$
DECLARE
    show_runtime integer;
    total bigint;
BEGIN
    SELECT runtime_minutes INTO show_runtime FROM titles WHERE id = p_title_id;
    SELECT COALESCE(SUM(_watch_correction(e.runtime_minutes, show_runtime)), 0) INTO total
    FROM episode_watches ew
    JOIN episodes e ON e.title_id = p_title_id AND e.season = ew.season AND e.episode_number = ew.episode
    WHERE ew.media_item_id = p_item_id AND e.runtime_minutes IS NOT NULL;
    RETURN total;
END;
$$;

CREATE FUNCTION _rating_owner_counts(p_user_id integer) RETURNS boolean
    LANGUAGE sql
    AS $$
    SELECT NOT COALESCE((SELECT banned FROM users WHERE id = p_user_id FOR NO KEY UPDATE), false);
$$;

CREATE FUNCTION _row_correction(p_item_id integer, p_season integer, p_episode integer) RETURNS bigint
    LANGUAGE plpgsql
    AS $$
DECLARE
    result bigint;
BEGIN
    SELECT _watch_correction(e.runtime_minutes, t.runtime_minutes) INTO result
    FROM media_items mi
    JOIN titles t ON t.id = mi.title_id
    JOIN episodes e ON e.title_id = mi.title_id AND e.season = p_season AND e.episode_number = p_episode
    WHERE mi.id = p_item_id AND e.runtime_minutes IS NOT NULL;
    RETURN COALESCE(result, 0);
END;
$$;

CREATE FUNCTION _watch_correction(p_runtime integer, p_show_runtime integer) RETURNS bigint
    LANGUAGE sql IMMUTABLE
    AS $$
    SELECT CASE
        WHEN p_runtime IS NULL THEN 0
        ELSE p_runtime - COALESCE(p_show_runtime, 40)
    END::bigint;
$$;

CREATE FUNCTION _watch_minutes_contribution(p_status text, p_episodes_watched integer, p_media_type text, p_runtime_minutes integer, p_total_episodes integer) RETURNS bigint
    LANGUAGE plpgsql IMMUTABLE
    AS $$
DECLARE
    eps bigint;
BEGIN
    IF p_media_type = 'film' THEN
        IF p_status = 'completed' THEN
            RETURN COALESCE(p_runtime_minutes, 110);
        END IF;
        RETURN 0;
    ELSIF p_media_type = 'tv_show' THEN
        eps := p_episodes_watched;
        IF p_status = 'completed' AND p_episodes_watched = 0 AND p_total_episodes IS NOT NULL THEN
            eps := p_total_episodes;
        END IF;
        RETURN eps * COALESCE(p_runtime_minutes, 40);
    END IF;
    RETURN 0;
END;
$$;

CREATE FUNCTION recompute_user_watch_minutes(target_user_id integer) RETURNS void
    LANGUAGE plpgsql
    AS $$
BEGIN
    UPDATE users
    SET total_watch_minutes = COALESCE((
        SELECT SUM(_watch_minutes_contribution(
            mi.status::text, mi.episodes_watched, t.media_type::text, t.runtime_minutes, t.total_episodes
        ) + _item_corrections(mi.id, mi.title_id))
        FROM media_items mi
        JOIN titles t ON t.id = mi.title_id
        WHERE mi.user_id = target_user_id
    ), 0)
    WHERE id = target_user_id;
END;
$$;

CREATE FUNCTION trg_episode_watches_correction_delete() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    UPDATE users SET total_watch_minutes = users.total_watch_minutes - d.delta
    FROM (
        SELECT mi.user_id, SUM(_watch_correction(e.runtime_minutes, t.runtime_minutes)) AS delta
        FROM old_watches AS w
        JOIN media_items AS mi ON mi.id = w.media_item_id
        JOIN titles AS t ON t.id = mi.title_id
        JOIN episodes AS e ON e.title_id = mi.title_id AND e.season = w.season AND e.episode_number = w.episode
        WHERE e.runtime_minutes IS NOT NULL
        GROUP BY mi.user_id
    ) AS d
    WHERE users.id = d.user_id AND d.delta <> 0;
    RETURN NULL;
END;
$$;

CREATE FUNCTION trg_episode_watches_correction_insert() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    UPDATE users SET total_watch_minutes = users.total_watch_minutes + d.delta
    FROM (
        SELECT mi.user_id, SUM(_watch_correction(e.runtime_minutes, t.runtime_minutes)) AS delta
        FROM new_watches AS w
        JOIN media_items AS mi ON mi.id = w.media_item_id
        JOIN titles AS t ON t.id = mi.title_id
        JOIN episodes AS e ON e.title_id = mi.title_id AND e.season = w.season AND e.episode_number = w.episode
        WHERE e.runtime_minutes IS NOT NULL
        GROUP BY mi.user_id
    ) AS d
    WHERE users.id = d.user_id AND d.delta <> 0;
    RETURN NULL;
END;
$$;

CREATE FUNCTION trg_episode_watches_correction_update() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    UPDATE users SET total_watch_minutes = users.total_watch_minutes + d.delta
    FROM (
        SELECT changes.user_id, SUM(changes.signed) AS delta
        FROM (
            SELECT mi.user_id, _watch_correction(e.runtime_minutes, t.runtime_minutes) AS signed
            FROM new_watches AS w
            JOIN media_items AS mi ON mi.id = w.media_item_id
            JOIN titles AS t ON t.id = mi.title_id
            JOIN episodes AS e ON e.title_id = mi.title_id AND e.season = w.season AND e.episode_number = w.episode
            WHERE e.runtime_minutes IS NOT NULL
            UNION ALL
            SELECT mi.user_id, -_watch_correction(e.runtime_minutes, t.runtime_minutes)
            FROM old_watches AS w
            JOIN media_items AS mi ON mi.id = w.media_item_id
            JOIN titles AS t ON t.id = mi.title_id
            JOIN episodes AS e ON e.title_id = mi.title_id AND e.season = w.season AND e.episode_number = w.episode
            WHERE e.runtime_minutes IS NOT NULL
        ) AS changes(user_id, signed)
        GROUP BY changes.user_id
    ) AS d
    WHERE users.id = d.user_id AND d.delta <> 0;
    RETURN NULL;
END;
$$;

CREATE FUNCTION trg_episode_watches_rating() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
DECLARE
    v_title_id integer;
    v_owner integer;
    v_season integer;
    v_episode integer;
    delta_sum integer;
    delta_count integer;
BEGIN
    IF TG_OP = 'DELETE' THEN
        IF OLD.rating IS NULL THEN
            RETURN OLD;
        END IF;
        SELECT title_id, user_id INTO v_title_id, v_owner FROM media_items WHERE id = OLD.media_item_id;
        v_season := OLD.season;
        v_episode := OLD.episode;
        delta_sum := -OLD.rating;
        delta_count := -1;
    ELSIF TG_OP = 'INSERT' THEN
        IF NEW.rating IS NULL THEN
            RETURN NEW;
        END IF;
        SELECT title_id, user_id INTO v_title_id, v_owner FROM media_items WHERE id = NEW.media_item_id;
        v_season := NEW.season;
        v_episode := NEW.episode;
        delta_sum := NEW.rating;
        delta_count := 1;
    ELSE -- UPDATE, rating changed (guarded by the trigger's own WHEN clause)
        SELECT title_id, user_id INTO v_title_id, v_owner FROM media_items WHERE id = NEW.media_item_id;
        v_season := NEW.season;
        v_episode := NEW.episode;
        delta_sum := COALESCE(NEW.rating, 0) - COALESCE(OLD.rating, 0);
        delta_count := (CASE WHEN NEW.rating IS NOT NULL THEN 1 ELSE 0 END)
                      - (CASE WHEN OLD.rating IS NOT NULL THEN 1 ELSE 0 END);
    END IF;

    IF v_title_id IS NULL OR NOT _rating_owner_counts(v_owner) THEN
        RETURN COALESCE(NEW, OLD);
    END IF;

    INSERT INTO episode_rating_aggregates (title_id, season, episode, rating_sum, rating_count)
    VALUES (v_title_id, v_season, v_episode, delta_sum, delta_count)
    ON CONFLICT (title_id, season, episode) DO UPDATE
    SET rating_sum = episode_rating_aggregates.rating_sum + EXCLUDED.rating_sum,
        rating_count = episode_rating_aggregates.rating_count + EXCLUDED.rating_count;

    RETURN COALESCE(NEW, OLD);
END;
$$;

CREATE FUNCTION trg_episodes_correction() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    IF TG_OP IN ('UPDATE', 'DELETE') AND OLD.runtime_minutes IS NOT NULL THEN
        UPDATE users u SET total_watch_minutes = u.total_watch_minutes - d.delta
        FROM (
            SELECT mi.user_id, SUM(_watch_correction(OLD.runtime_minutes, t.runtime_minutes)) AS delta
            FROM episode_watches ew
            JOIN media_items mi ON mi.id = ew.media_item_id
            JOIN titles t ON t.id = mi.title_id
            WHERE mi.title_id = OLD.title_id AND ew.season = OLD.season AND ew.episode = OLD.episode_number
            GROUP BY mi.user_id
        ) AS d
        WHERE u.id = d.user_id AND d.delta <> 0;
    END IF;
    IF TG_OP IN ('UPDATE', 'INSERT') AND NEW.runtime_minutes IS NOT NULL THEN
        UPDATE users u SET total_watch_minutes = u.total_watch_minutes + d.delta
        FROM (
            SELECT mi.user_id, SUM(_watch_correction(NEW.runtime_minutes, t.runtime_minutes)) AS delta
            FROM episode_watches ew
            JOIN media_items mi ON mi.id = ew.media_item_id
            JOIN titles t ON t.id = mi.title_id
            WHERE mi.title_id = NEW.title_id AND ew.season = NEW.season AND ew.episode = NEW.episode_number
            GROUP BY mi.user_id
        ) AS d
        WHERE u.id = d.user_id AND d.delta <> 0;
    END IF;
    RETURN COALESCE(NEW, OLD);
END;
$$;

CREATE FUNCTION trg_media_items_correction_delete() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
DECLARE
    d bigint;
BEGIN
    d := _item_corrections(OLD.id, OLD.title_id);
    IF d <> 0 THEN
        UPDATE users SET total_watch_minutes = total_watch_minutes - d WHERE id = OLD.user_id;
    END IF;
    RETURN OLD;
END;
$$;

CREATE FUNCTION trg_media_items_correction_relink() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
DECLARE
    d bigint;
BEGIN
    d := _item_corrections(NEW.id, NEW.title_id) - _item_corrections(OLD.id, OLD.title_id);
    IF d <> 0 THEN
        UPDATE users SET total_watch_minutes = total_watch_minutes + d WHERE id = NEW.user_id;
    END IF;
    RETURN NEW;
END;
$$;

CREATE FUNCTION trg_media_items_rating() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    IF NOT _rating_owner_counts(CASE WHEN TG_OP = 'DELETE' THEN OLD.user_id ELSE NEW.user_id END) THEN
        RETURN COALESCE(NEW, OLD);
    END IF;
    IF TG_OP = 'DELETE' THEN
        IF OLD.rating IS NOT NULL THEN
            UPDATE titles SET rating_sum = rating_sum - OLD.rating, rating_count = rating_count - 1
            WHERE id = OLD.title_id;
        END IF;
        RETURN OLD;
    ELSIF TG_OP = 'INSERT' THEN
        IF NEW.rating IS NOT NULL THEN
            UPDATE titles SET rating_sum = rating_sum + NEW.rating, rating_count = rating_count + 1
            WHERE id = NEW.title_id;
        END IF;
        RETURN NEW;
    ELSIF OLD.title_id IS DISTINCT FROM NEW.title_id THEN
        -- a relink or a title merge moved the entry: its overall rating and
        -- its episode ratings leave the old title and join the new one
        IF OLD.rating IS NOT NULL THEN
            UPDATE titles SET rating_sum = rating_sum - OLD.rating, rating_count = rating_count - 1
            WHERE id = OLD.title_id;
        END IF;
        IF NEW.rating IS NOT NULL THEN
            UPDATE titles SET rating_sum = rating_sum + NEW.rating, rating_count = rating_count + 1
            WHERE id = NEW.title_id;
        END IF;
        INSERT INTO episode_rating_aggregates (title_id, season, episode, rating_sum, rating_count)
        SELECT moved.title_id, ew.season, ew.episode, moved.sign * ew.rating, moved.sign
        FROM episode_watches ew
        CROSS JOIN (VALUES (OLD.title_id, -1), (NEW.title_id, 1)) AS moved(title_id, sign)
        WHERE ew.media_item_id = NEW.id AND ew.rating IS NOT NULL
        ON CONFLICT (title_id, season, episode) DO UPDATE
        SET rating_sum = episode_rating_aggregates.rating_sum + EXCLUDED.rating_sum,
            rating_count = episode_rating_aggregates.rating_count + EXCLUDED.rating_count;
        RETURN NEW;
    ELSE -- UPDATE, rating changed (guarded by the trigger's own WHEN clause)
        UPDATE titles
        SET rating_sum = rating_sum + COALESCE(NEW.rating, 0) - COALESCE(OLD.rating, 0),
            rating_count = rating_count
                + (CASE WHEN NEW.rating IS NOT NULL THEN 1 ELSE 0 END)
                - (CASE WHEN OLD.rating IS NOT NULL THEN 1 ELSE 0 END)
        WHERE id = NEW.title_id;
        RETURN NEW;
    END IF;
END;
$$;

CREATE FUNCTION trg_media_items_status_history() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    INSERT INTO status_changes (media_item_id, status, changed_at)
    VALUES (NEW.id, NEW.status, clock_timestamp());
    RETURN NEW;
END;
$$;

CREATE FUNCTION trg_media_items_watch_minutes() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
DECLARE
    old_title record;
    new_title record;
    old_contribution bigint := 0;
    new_contribution bigint := 0;
BEGIN
    -- each side uses its own title: a relink or a title merge moves the row
    -- to a title with a different runtime
    IF TG_OP IN ('UPDATE', 'DELETE') THEN
        SELECT media_type, runtime_minutes, total_episodes INTO old_title FROM titles WHERE id = OLD.title_id;
        old_contribution := _watch_minutes_contribution(
            OLD.status::text, OLD.episodes_watched, old_title.media_type::text,
            old_title.runtime_minutes, old_title.total_episodes
        );
    END IF;
    IF TG_OP IN ('UPDATE', 'INSERT') THEN
        SELECT media_type, runtime_minutes, total_episodes INTO new_title FROM titles WHERE id = NEW.title_id;
        new_contribution := _watch_minutes_contribution(
            NEW.status::text, NEW.episodes_watched, new_title.media_type::text,
            new_title.runtime_minutes, new_title.total_episodes
        );
    END IF;

    IF TG_OP = 'DELETE' THEN
        UPDATE users SET total_watch_minutes = total_watch_minutes - old_contribution WHERE id = OLD.user_id;
        RETURN OLD;
    ELSIF TG_OP = 'INSERT' THEN
        UPDATE users SET total_watch_minutes = total_watch_minutes + new_contribution WHERE id = NEW.user_id;
        RETURN NEW;
    ELSE
        IF OLD.user_id IS DISTINCT FROM NEW.user_id THEN
            UPDATE users SET total_watch_minutes = total_watch_minutes - old_contribution WHERE id = OLD.user_id;
            UPDATE users SET total_watch_minutes = total_watch_minutes + new_contribution WHERE id = NEW.user_id;
        ELSIF old_contribution IS DISTINCT FROM new_contribution THEN
            UPDATE users SET total_watch_minutes = total_watch_minutes + (new_contribution - old_contribution)
            WHERE id = NEW.user_id;
        END IF;
        RETURN NEW;
    END IF;
END;
$$;

CREATE FUNCTION trg_titles_correction() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
DECLARE
    old_r integer := COALESCE(OLD.runtime_minutes, 40);
    new_r integer := COALESCE(NEW.runtime_minutes, 40);
BEGIN
    IF old_r <> new_r THEN
        UPDATE users u SET total_watch_minutes = u.total_watch_minutes - (new_r - old_r) * d.n
        FROM (
            SELECT mi.user_id, COUNT(*) AS n
            FROM episode_watches ew
            JOIN media_items mi ON mi.id = ew.media_item_id
            JOIN episodes e ON e.title_id = mi.title_id AND e.season = ew.season AND e.episode_number = ew.episode
            WHERE mi.title_id = NEW.id AND e.runtime_minutes IS NOT NULL
            GROUP BY mi.user_id
        ) AS d
        WHERE u.id = d.user_id;
    END IF;
    RETURN NEW;
END;
$$;

CREATE FUNCTION trg_titles_watch_minutes() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    UPDATE users
    SET total_watch_minutes = total_watch_minutes + d.delta
    FROM (
        SELECT
            mi.user_id,
            _watch_minutes_contribution(
                mi.status::text, mi.episodes_watched, NEW.media_type::text, NEW.runtime_minutes, NEW.total_episodes
            )
            - _watch_minutes_contribution(
                mi.status::text, mi.episodes_watched, OLD.media_type::text, OLD.runtime_minutes, OLD.total_episodes
            ) AS delta
        FROM media_items mi
        WHERE mi.title_id = NEW.id
    ) AS d
    WHERE users.id = d.user_id AND d.delta != 0;
    RETURN NEW;
END;
$$;

CREATE FUNCTION trg_users_count() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    IF TG_OP = 'INSERT' THEN
        IF NEW.email_confirmed AND NOT NEW.banned THEN
            UPDATE app_counters SET total_users = total_users + 1 WHERE id = 1;
        END IF;
        RETURN NEW;
    ELSIF TG_OP = 'DELETE' THEN
        IF OLD.email_confirmed AND NOT OLD.banned THEN
            UPDATE app_counters SET total_users = total_users - 1 WHERE id = 1;
        END IF;
        RETURN OLD;
    END IF;
    RETURN NULL;
END;
$$;

CREATE FUNCTION trg_users_counted() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
DECLARE
    was BOOLEAN := OLD.email_confirmed AND NOT OLD.banned;
    now_counted BOOLEAN := NEW.email_confirmed AND NOT NEW.banned;
BEGIN
    IF now_counted AND NOT was THEN
        UPDATE app_counters SET total_users = total_users + 1 WHERE id = 1;
    ELSIF was AND NOT now_counted THEN
        UPDATE app_counters SET total_users = total_users - 1 WHERE id = 1;
    END IF;
    RETURN NEW;
END;
$$;

CREATE FUNCTION trg_users_ratings_banned() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    IF NEW.banned THEN
        PERFORM _apply_user_ratings(NEW.id, -1);
    ELSE
        PERFORM _apply_user_ratings(NEW.id, 1);
    END IF;
    RETURN NEW;
END;
$$;

CREATE TABLE admin_accounts (
    user_id integer NOT NULL,
    role character varying(20) NOT NULL,
    granted_at timestamp with time zone NOT NULL,
    CONSTRAINT ck_admin_accounts_role CHECK (((role)::text = ANY ((ARRAY['admin'::character varying, 'moderator'::character varying])::text[])))
);

CREATE TABLE admin_devices (
    id integer NOT NULL,
    user_id integer NOT NULL,
    name character varying(60) NOT NULL,
    public_key bytea NOT NULL,
    created_at timestamp with time zone NOT NULL,
    last_used_at timestamp with time zone,
    acknowledged_at timestamp with time zone
);

CREATE SEQUENCE admin_devices_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE admin_devices_id_seq OWNED BY admin_devices.id;

CREATE TABLE alembic_version (
    version_num character varying(32) NOT NULL
);

CREATE TABLE app_counters (
    id integer NOT NULL,
    total_users integer DEFAULT 0 NOT NULL,
    CONSTRAINT ck_app_counters_singleton CHECK ((id = 1))
);

CREATE SEQUENCE app_counters_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE app_counters_id_seq OWNED BY app_counters.id;

CREATE TABLE app_releases (
    id integer NOT NULL,
    platform character varying NOT NULL,
    version character varying NOT NULL,
    blake3 character varying(64) NOT NULL,
    sha256 character varying(64) NOT NULL,
    size_bytes bigint NOT NULL,
    changelog text,
    uploaded_at timestamp with time zone NOT NULL,
    signature character varying(2048)
);

CREATE SEQUENCE app_releases_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE app_releases_id_seq OWNED BY app_releases.id;

CREATE TABLE authenticator_recovery_codes (
    id integer NOT NULL,
    user_id integer NOT NULL,
    code_hash character varying(64) NOT NULL,
    used_at timestamp with time zone
);

CREATE SEQUENCE authenticator_recovery_codes_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE authenticator_recovery_codes_id_seq OWNED BY authenticator_recovery_codes.id;

CREATE TABLE authors (
    id integer NOT NULL,
    openlibrary_author_id character varying(20),
    name character varying(300) NOT NULL
);

CREATE SEQUENCE authors_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE authors_id_seq OWNED BY authors.id;

CREATE TABLE banned_ips (
    id integer NOT NULL,
    ip character varying(45) NOT NULL,
    reason character varying(255) NOT NULL,
    created_at timestamp with time zone NOT NULL
);

CREATE SEQUENCE banned_ips_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE banned_ips_id_seq OWNED BY banned_ips.id;

CREATE TABLE comment_likes (
    id integer NOT NULL,
    comment_id integer NOT NULL,
    user_id integer NOT NULL,
    value integer DEFAULT 1 NOT NULL,
    CONSTRAINT ck_comment_like_value CHECK ((value = ANY (ARRAY['-1'::integer, 1])))
);

CREATE SEQUENCE comment_likes_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE comment_likes_id_seq OWNED BY comment_likes.id;

CREATE TABLE comment_reports (
    id integer NOT NULL,
    comment_id integer NOT NULL,
    user_id integer NOT NULL,
    reason character varying(500) NOT NULL,
    created_at timestamp with time zone NOT NULL
);

CREATE SEQUENCE comment_reports_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE comment_reports_id_seq OWNED BY comment_reports.id;

CREATE TABLE comments (
    id integer NOT NULL,
    user_id integer,
    text text NOT NULL,
    created_at timestamp with time zone NOT NULL,
    season integer,
    episode integer,
    title_id integer,
    parent_id integer,
    CONSTRAINT ck_comments_placeholder_empty CHECK (((user_id IS NOT NULL) OR (text = ''::text))),
    CONSTRAINT ck_comments_reply_unscoped CHECK (((parent_id IS NULL) OR ((title_id IS NULL) AND (season IS NULL) AND (episode IS NULL)))),
    CONSTRAINT ck_comments_root_has_title CHECK (((parent_id IS NOT NULL) OR (title_id IS NOT NULL)))
);

CREATE SEQUENCE comments_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE comments_id_seq OWNED BY comments.id;

CREATE TABLE companies (
    id integer NOT NULL,
    tmdb_id integer NOT NULL,
    name character varying(200) NOT NULL
);

CREATE SEQUENCE companies_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE companies_id_seq OWNED BY companies.id;

CREATE TABLE editions (
    id integer NOT NULL,
    title_id integer NOT NULL,
    openlibrary_edition_id character varying(20) NOT NULL,
    isbn_13 character varying(13),
    isbn_10 character varying(10),
    page_count integer,
    publisher character varying(300),
    publish_year integer,
    language character varying(3),
    cover_id integer,
    CONSTRAINT ck_edition_page_count_positive CHECK ((page_count > 0))
);

CREATE SEQUENCE editions_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE editions_id_seq OWNED BY editions.id;

CREATE TABLE email_confirmation_codes (
    id integer NOT NULL,
    user_id integer NOT NULL,
    code_hash character varying(255) NOT NULL,
    purpose character varying(20) NOT NULL,
    attempts integer DEFAULT 0 NOT NULL,
    created_at timestamp with time zone NOT NULL,
    expires_at timestamp with time zone NOT NULL,
    consumed_at timestamp with time zone
);

CREATE SEQUENCE email_confirmation_codes_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE email_confirmation_codes_id_seq OWNED BY email_confirmation_codes.id;

CREATE TABLE endpoint_stats (
    id integer NOT NULL,
    method character varying(10) NOT NULL,
    path character varying(200) NOT NULL,
    user_id integer,
    count integer NOT NULL,
    last_at timestamp with time zone NOT NULL
);

CREATE SEQUENCE endpoint_stats_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE endpoint_stats_id_seq OWNED BY endpoint_stats.id;

CREATE TABLE episode_custom_stills (
    id integer NOT NULL,
    media_item_id integer NOT NULL,
    season integer NOT NULL,
    episode integer NOT NULL,
    still_image_id integer NOT NULL
);

CREATE SEQUENCE episode_custom_stills_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE episode_custom_stills_id_seq OWNED BY episode_custom_stills.id;

CREATE TABLE episode_rating_aggregates (
    id integer NOT NULL,
    title_id integer NOT NULL,
    season integer NOT NULL,
    episode integer NOT NULL,
    rating_sum bigint DEFAULT '0'::bigint NOT NULL,
    rating_count integer DEFAULT 0 NOT NULL
);

CREATE SEQUENCE episode_rating_aggregates_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE episode_rating_aggregates_id_seq OWNED BY episode_rating_aggregates.id;

CREATE TABLE episode_watches (
    id integer NOT NULL,
    media_item_id integer NOT NULL,
    season integer NOT NULL,
    episode integer NOT NULL,
    rating integer,
    watched_at timestamp with time zone NOT NULL,
    utc_offset_minutes smallint,
    date_origin dateorigin,
    provider_id integer,
    screen watchscreen,
    CONSTRAINT ck_episode_watch_rating_range CHECK (((rating >= 1) AND (rating <= 100))),
    CONSTRAINT ck_episode_watch_utc_offset_range CHECK (((utc_offset_minutes >= '-840'::integer) AND (utc_offset_minutes <= 840)))
);

CREATE SEQUENCE episode_watches_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE episode_watches_id_seq OWNED BY episode_watches.id;

CREATE TABLE episodes (
    id integer NOT NULL,
    title_id integer NOT NULL,
    season integer NOT NULL,
    episode_number integer NOT NULL,
    name character varying(300),
    air_date date,
    updated_at timestamp with time zone NOT NULL,
    runtime_minutes integer,
    CONSTRAINT ck_episode_runtime_positive CHECK ((runtime_minutes > 0))
);

CREATE SEQUENCE episodes_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE episodes_id_seq OWNED BY episodes.id;

CREATE TABLE export_jobs (
    user_id integer NOT NULL,
    queued_at timestamp with time zone NOT NULL,
    finished boolean NOT NULL,
    error text,
    completed_at timestamp with time zone
);

CREATE TABLE external_images (
    id integer NOT NULL,
    source character varying(20) NOT NULL,
    key character varying(255) NOT NULL,
    image_id integer NOT NULL
);

CREATE SEQUENCE external_images_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE external_images_id_seq OWNED BY external_images.id;

CREATE TABLE follows (
    id integer NOT NULL,
    follower_id integer NOT NULL,
    followed_id integer NOT NULL,
    created_at timestamp with time zone NOT NULL,
    CONSTRAINT ck_follow_not_self CHECK ((follower_id <> followed_id))
);

CREATE SEQUENCE follows_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE follows_id_seq OWNED BY follows.id;

CREATE TABLE genres (
    id integer NOT NULL,
    name character varying(100) NOT NULL
);

CREATE SEQUENCE genres_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE genres_id_seq OWNED BY genres.id;

CREATE TABLE images (
    id integer NOT NULL,
    hash character varying(64) NOT NULL,
    size_bytes integer NOT NULL,
    created_at timestamp with time zone NOT NULL,
    source_url character varying(500)
);

CREATE SEQUENCE images_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE images_id_seq OWNED BY images.id;

CREATE TABLE import_jobs (
    user_id integer NOT NULL,
    finished boolean DEFAULT false NOT NULL,
    error text,
    summary jsonb,
    updated_at timestamp with time zone DEFAULT now() NOT NULL,
    kind character varying(30) DEFAULT 'tvtime'::character varying NOT NULL
);

CREATE TABLE invite_codes (
    id integer NOT NULL,
    code character varying(32) NOT NULL,
    created_by_user_id integer,
    max_uses integer,
    uses integer NOT NULL,
    expires_at timestamp with time zone,
    revoked boolean NOT NULL,
    created_at timestamp with time zone NOT NULL,
    created_by_admin character varying(150),
    last_used_at timestamp with time zone
);

CREATE SEQUENCE invite_codes_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE invite_codes_id_seq OWNED BY invite_codes.id;

CREATE TABLE legal_notices (
    user_id integer NOT NULL,
    document_date date NOT NULL,
    applies_on date NOT NULL,
    notified_at timestamp with time zone,
    emailed_at timestamp with time zone,
    created_at timestamp with time zone NOT NULL
);

CREATE TABLE list_items (
    id integer NOT NULL,
    list_id integer NOT NULL,
    title_id integer NOT NULL,
    "position" integer NOT NULL,
    created_at timestamp with time zone NOT NULL
);

CREATE SEQUENCE list_items_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE list_items_id_seq OWNED BY list_items.id;

CREATE TABLE lists (
    id integer NOT NULL,
    user_id integer NOT NULL,
    name character varying(100) NOT NULL,
    created_at timestamp with time zone NOT NULL,
    updated_at timestamp with time zone NOT NULL
);

CREATE SEQUENCE lists_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE lists_id_seq OWNED BY lists.id;

CREATE TABLE login_events (
    id integer NOT NULL,
    user_id integer NOT NULL,
    created_at timestamp with time zone NOT NULL
);

CREATE SEQUENCE login_events_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE login_events_id_seq OWNED BY login_events.id;

CREATE TABLE media_items (
    id integer NOT NULL,
    user_id integer NOT NULL,
    url character varying(500),
    status watchstatus NOT NULL,
    rating integer,
    notes text,
    current_season integer,
    current_episode integer,
    episodes_watched integer NOT NULL,
    is_favorite boolean NOT NULL,
    created_at timestamp with time zone NOT NULL,
    updated_at timestamp with time zone NOT NULL,
    title_id integer NOT NULL,
    custom_poster_image_id integer,
    custom_backdrop_image_id integer,
    last_watched_at timestamp with time zone,
    pages_read integer DEFAULT 0 NOT NULL,
    edition_pages integer,
    edition_id integer,
    edition_source editionsource,
    wanted_edition_id character varying(20),
    renar_trackers_at_add integer,
    tmdb_votes_at_add integer,
    CONSTRAINT ck_media_item_edition_pages CHECK ((edition_pages > 0)),
    CONSTRAINT ck_media_item_pages_read CHECK ((pages_read >= 0)),
    CONSTRAINT ck_media_item_rating_range CHECK (((rating >= 1) AND (rating <= 100))),
    CONSTRAINT ck_media_item_renar_trackers_at_add CHECK ((renar_trackers_at_add >= 0)),
    CONSTRAINT ck_media_item_tmdb_votes_at_add CHECK ((tmdb_votes_at_add >= 0))
);

CREATE SEQUENCE media_items_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE media_items_id_seq OWNED BY media_items.id;

CREATE TABLE moderation_decision_reporters (
    id integer NOT NULL,
    decision_id integer NOT NULL,
    reporter_id integer NOT NULL,
    email_status mailstatus NOT NULL
);

CREATE SEQUENCE moderation_decision_reporters_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE moderation_decision_reporters_id_seq OWNED BY moderation_decision_reporters.id;

CREATE TABLE moderation_decisions (
    id integer NOT NULL,
    action moderationaction NOT NULL,
    reason moderationreason NOT NULL,
    note text,
    moderator character varying(255) NOT NULL,
    user_id integer,
    username character varying(50) NOT NULL,
    target_id integer,
    content_excerpt text,
    from_report boolean NOT NULL,
    created_at timestamp with time zone NOT NULL,
    measure_ended_at timestamp with time zone,
    email_status mailstatus NOT NULL,
    reporters_notified integer NOT NULL,
    new_username character varying(50)
);

CREATE SEQUENCE moderation_decisions_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE moderation_decisions_id_seq OWNED BY moderation_decisions.id;

CREATE TABLE networks (
    id integer NOT NULL,
    tmdb_id integer NOT NULL,
    name character varying(200) NOT NULL
);

CREATE SEQUENCE networks_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE networks_id_seq OWNED BY networks.id;

CREATE TABLE notifications (
    id integer NOT NULL,
    user_id integer NOT NULL,
    media_item_id integer,
    kind character varying(30) NOT NULL,
    title character varying(300) NOT NULL,
    body character varying(500) NOT NULL,
    season integer,
    episode integer,
    read boolean NOT NULL,
    created_at timestamp with time zone NOT NULL
);

CREATE SEQUENCE notifications_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE notifications_id_seq OWNED BY notifications.id;

CREATE TABLE people (
    id integer NOT NULL,
    tmdb_id integer NOT NULL,
    name character varying(200) NOT NULL,
    profile_path character varying(300),
    last_seen_at timestamp with time zone
);

CREATE SEQUENCE people_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE people_id_seq OWNED BY people.id;

CREATE TABLE periodic_task_runs (
    task_key character varying NOT NULL,
    last_started_at timestamp with time zone,
    last_finished_at timestamp with time zone,
    last_status character varying,
    last_detail text DEFAULT ''::text NOT NULL,
    enabled boolean DEFAULT true NOT NULL,
    interval_minutes integer
);

CREATE TABLE released_usernames (
    id integer NOT NULL,
    username character varying(50) NOT NULL,
    released_at timestamp with time zone NOT NULL,
    username_key character varying NOT NULL
);

CREATE SEQUENCE released_usernames_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE released_usernames_id_seq OWNED BY released_usernames.id;

CREATE TABLE request_days (
    id integer NOT NULL,
    user_id integer NOT NULL,
    day date NOT NULL,
    count integer NOT NULL
);

CREATE SEQUENCE request_days_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE request_days_id_seq OWNED BY request_days.id;

CREATE TABLE review_likes (
    id integer NOT NULL,
    review_id integer NOT NULL,
    user_id integer NOT NULL,
    value integer NOT NULL,
    CONSTRAINT ck_review_like_value CHECK ((value = ANY (ARRAY['-1'::integer, 1])))
);

CREATE SEQUENCE review_likes_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE review_likes_id_seq OWNED BY review_likes.id;

CREATE TABLE review_reports (
    id integer NOT NULL,
    review_id integer NOT NULL,
    reporter_id integer NOT NULL,
    reason character varying(500) NOT NULL,
    created_at timestamp with time zone NOT NULL
);

CREATE SEQUENCE review_reports_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE review_reports_id_seq OWNED BY review_reports.id;

CREATE TABLE review_whitelist (
    id integer NOT NULL,
    user_id integer NOT NULL,
    created_at timestamp with time zone NOT NULL
);

CREATE SEQUENCE review_whitelist_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE review_whitelist_id_seq OWNED BY review_whitelist.id;

CREATE TABLE reviews (
    id integer NOT NULL,
    user_id integer NOT NULL,
    title_id integer NOT NULL,
    text text NOT NULL,
    rating integer NOT NULL,
    created_at timestamp with time zone NOT NULL,
    updated_at timestamp with time zone NOT NULL,
    CONSTRAINT ck_review_rating_range CHECK (((rating >= 1) AND (rating <= 100)))
);

CREATE SEQUENCE reviews_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE reviews_id_seq OWNED BY reviews.id;

CREATE TABLE season_ratings (
    id integer NOT NULL,
    media_item_id integer NOT NULL,
    season integer NOT NULL,
    rating integer NOT NULL,
    created_at timestamp with time zone NOT NULL,
    updated_at timestamp with time zone NOT NULL,
    CONSTRAINT ck_season_rating_range CHECK (((rating >= 1) AND (rating <= 100)))
);

CREATE SEQUENCE season_ratings_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE season_ratings_id_seq OWNED BY season_ratings.id;

CREATE TABLE site_settings (
    id integer NOT NULL,
    invite_only boolean DEFAULT false NOT NULL,
    registration_open boolean DEFAULT true NOT NULL,
    auth_rate_limit_per_minute integer NOT NULL,
    register_per_hour_per_ip integer NOT NULL,
    rate_limit_per_minute integer NOT NULL,
    flood_ban_per_minute integer NOT NULL,
    login_backoff_threshold integer NOT NULL,
    login_backoff_account_threshold integer NOT NULL,
    login_backoff_minutes integer NOT NULL,
    probe_ban_threshold integer NOT NULL,
    probe_window_minutes integer NOT NULL,
    ban_minutes integer NOT NULL,
    strike_ban_threshold integer NOT NULL,
    trust_proxy_headers boolean DEFAULT false NOT NULL,
    exempt_ips jsonb DEFAULT '["127.0.0.1", "::1"]'::jsonb NOT NULL,
    tmdb_db_cache_hours integer DEFAULT 24 NOT NULL,
    turnstile_enabled boolean DEFAULT true NOT NULL,
    premium_style_enabled boolean DEFAULT true NOT NULL,
    premium_verification_enabled boolean DEFAULT true NOT NULL,
    premium_background_enabled boolean DEFAULT true NOT NULL,
    premium_themes_enabled boolean DEFAULT true NOT NULL,
    premium_progress_style_enabled boolean DEFAULT true NOT NULL,
    premium_episode_label_enabled boolean DEFAULT true NOT NULL,
    premium_ranking_enabled boolean DEFAULT true NOT NULL,
    email_confirmation_enabled boolean DEFAULT true NOT NULL,
    email_sender_address character varying DEFAULT 'noreply@renar.app'::character varying NOT NULL,
    email_sender_name character varying DEFAULT 'Renar'::character varying NOT NULL,
    confirmation_code_ttl_minutes integer DEFAULT 15 NOT NULL,
    email_confirmation_grace_days integer DEFAULT 7 NOT NULL,
    unconfirmed_account_cleanup_days integer DEFAULT 14 NOT NULL,
    turnstile_dev_hostnames jsonb DEFAULT '[]'::jsonb NOT NULL,
    username_cooldown_days integer DEFAULT 30 NOT NULL,
    deletion_grace_days integer DEFAULT 30 NOT NULL,
    username_check_per_minute integer DEFAULT 60 NOT NULL,
    premium_badge_progress_enabled boolean DEFAULT true NOT NULL,
    premium_badge_showcase_enabled boolean DEFAULT true NOT NULL,
    CONSTRAINT ck_site_settings_singleton CHECK ((id = 1))
);

CREATE SEQUENCE site_settings_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE site_settings_id_seq OWNED BY site_settings.id;

CREATE TABLE status_changes (
    id integer NOT NULL,
    media_item_id integer NOT NULL,
    status watchstatus NOT NULL,
    changed_at timestamp with time zone
);

CREATE SEQUENCE status_changes_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE status_changes_id_seq OWNED BY status_changes.id;

CREATE TABLE streaming_providers (
    id integer NOT NULL,
    name character varying(100) NOT NULL,
    logo_path character varying(300)
);

CREATE SEQUENCE streaming_providers_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE streaming_providers_id_seq OWNED BY streaming_providers.id;

CREATE TABLE strikes (
    id integer NOT NULL,
    ip character varying(45) NOT NULL,
    count integer NOT NULL,
    reason character varying(255) NOT NULL,
    banned_until timestamp with time zone,
    last_offense_at timestamp with time zone NOT NULL
);

CREATE SEQUENCE strikes_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE strikes_id_seq OWNED BY strikes.id;

CREATE TABLE tester_invites (
    email character varying(255) NOT NULL,
    created_at timestamp with time zone NOT NULL,
    CONSTRAINT ck_tester_invites_email_normalized CHECK (((email)::text = lower(btrim((email)::text))))
);

CREATE TABLE title_adaptations (
    source_title_id integer NOT NULL,
    adaptation_title_id integer NOT NULL,
    match adaptationmatch NOT NULL,
    fetched_at timestamp with time zone NOT NULL,
    CONSTRAINT ck_title_adaptation_two_titles CHECK ((source_title_id <> adaptation_title_id))
);

CREATE TABLE title_authors (
    title_id integer NOT NULL,
    author_id integer NOT NULL,
    "position" smallint NOT NULL
);

CREATE TABLE title_companies (
    title_id integer NOT NULL,
    company_id integer NOT NULL
);

CREATE TABLE title_countries (
    title_id integer NOT NULL,
    country_code character varying(2) NOT NULL
);

CREATE TABLE title_genres (
    title_id integer NOT NULL,
    genre_id integer NOT NULL
);

CREATE TABLE title_networks (
    title_id integer NOT NULL,
    network_id integer NOT NULL
);

CREATE TABLE title_people (
    title_id integer NOT NULL,
    person_id integer NOT NULL,
    role personrole NOT NULL,
    "position" integer NOT NULL,
    "character" character varying(300)
);

CREATE TABLE title_redirects (
    old_id integer NOT NULL,
    new_id integer NOT NULL
);

CREATE SEQUENCE title_redirects_old_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE title_redirects_old_id_seq OWNED BY title_redirects.old_id;

CREATE TABLE titles (
    id integer NOT NULL,
    media_type mediatype NOT NULL,
    tmdb_id integer,
    title_key character varying(300),
    title character varying(300) NOT NULL,
    year integer,
    poster_url character varying(500),
    runtime_minutes integer,
    total_episodes integer,
    created_at timestamp with time zone NOT NULL,
    updated_at timestamp with time zone NOT NULL,
    total_seasons integer,
    overview text,
    tagline character varying(500),
    show_status character varying(30),
    next_episode_air_date date,
    next_episode_season integer,
    next_episode_number integer,
    next_episode_name character varying(300),
    release_date date,
    backdrop_url character varying(500),
    original_title character varying(300),
    rating_sum bigint DEFAULT '0'::bigint NOT NULL,
    rating_count integer DEFAULT 0 NOT NULL,
    tvdb_id integer,
    imdb_id character varying(20),
    wikidata_id character varying(20),
    original_language character varying(10),
    openlibrary_work_id character varying(20),
    page_count integer,
    adaptations_checked_at timestamp with time zone,
    last_seen_at timestamp with time zone,
    tmdb_vote_count integer,
    CONSTRAINT ck_title_page_count_positive CHECK ((page_count > 0)),
    CONSTRAINT ck_title_tmdb_vote_count CHECK ((tmdb_vote_count >= 0))
);

CREATE SEQUENCE titles_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE titles_id_seq OWNED BY titles.id;

CREATE TABLE tmdb_cache (
    id integer NOT NULL,
    title_id integer NOT NULL,
    kind character varying(10) NOT NULL,
    season integer NOT NULL,
    payload jsonb NOT NULL,
    fetched_at timestamp with time zone NOT NULL,
    language character varying(5) NOT NULL
);

CREATE SEQUENCE tmdb_cache_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE tmdb_cache_id_seq OWNED BY tmdb_cache.id;

CREATE TABLE turnstile_widget_sessions (
    id character varying(64) NOT NULL,
    token text,
    created_at timestamp with time zone NOT NULL
);

CREATE TABLE user_authenticators (
    user_id integer NOT NULL,
    secret_enc bytea,
    pending_secret_enc bytea,
    version integer DEFAULT 0 NOT NULL,
    last_step bigint
);

CREATE TABLE user_badges (
    id integer NOT NULL,
    user_id integer NOT NULL,
    badge_code character varying(40) NOT NULL,
    title_id integer,
    tier integer NOT NULL,
    earned_at timestamp with time zone NOT NULL,
    seen_at timestamp with time zone,
    showcase_position integer,
    CONSTRAINT ck_user_badge_showcase CHECK (((showcase_position >= 1) AND (showcase_position <= 6))),
    CONSTRAINT ck_user_badge_tier CHECK ((tier >= 1))
);

CREATE SEQUENCE user_badges_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE user_badges_id_seq OWNED BY user_badges.id;

CREATE TABLE user_blocks (
    id integer NOT NULL,
    blocker_id integer NOT NULL,
    blocked_id integer NOT NULL,
    created_at timestamp with time zone NOT NULL,
    CONSTRAINT ck_user_block_not_self CHECK ((blocker_id <> blocked_id))
);

CREATE SEQUENCE user_blocks_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE user_blocks_id_seq OWNED BY user_blocks.id;

CREATE TABLE user_reports (
    id integer NOT NULL,
    reported_user_id integer NOT NULL,
    reporter_id integer NOT NULL,
    reason character varying(500) NOT NULL,
    created_at timestamp with time zone NOT NULL,
    CONSTRAINT ck_user_report_not_self CHECK ((reported_user_id <> reporter_id))
);

CREATE SEQUENCE user_reports_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE user_reports_id_seq OWNED BY user_reports.id;

CREATE TABLE user_streaks (
    user_id integer NOT NULL,
    last_day date NOT NULL,
    run_days integer NOT NULL,
    longest integer NOT NULL,
    CONSTRAINT ck_user_streak_longest CHECK ((longest >= run_days)),
    CONSTRAINT ck_user_streak_run CHECK ((run_days >= 0))
);

CREATE TABLE users (
    id integer NOT NULL,
    username character varying(50) NOT NULL,
    email character varying(255) NOT NULL,
    password_hash character varying(255) NOT NULL,
    created_at timestamp with time zone NOT NULL,
    avatar_id integer,
    banned boolean DEFAULT false NOT NULL,
    ban_reason character varying(255),
    last_active_at timestamp with time zone,
    language character varying(10) DEFAULT 'en'::character varying NOT NULL,
    premium_until timestamp with time zone,
    verified boolean DEFAULT false NOT NULL,
    verification_requested boolean DEFAULT false NOT NULL,
    ring_color character varying(7),
    name_color character varying(7),
    background_id integer,
    theme character varying(20) DEFAULT 'gruvbox'::character varying NOT NULL,
    home_hero_enabled boolean DEFAULT true NOT NULL,
    home_on_launch boolean DEFAULT true NOT NULL,
    home_progress_style character varying(20) DEFAULT 'rings'::character varying NOT NULL,
    home_season_color character varying(7),
    home_series_color character varying(7),
    show_original_titles boolean DEFAULT false NOT NULL,
    has_seen_welcome boolean DEFAULT false NOT NULL,
    total_watch_minutes bigint DEFAULT 0 NOT NULL,
    episode_label_style character varying(20) DEFAULT 'cross'::character varying NOT NULL,
    status_colors jsonb,
    email_confirmed boolean DEFAULT false NOT NULL,
    pending_email character varying(255),
    password_changed_at timestamp with time zone,
    email_confirmation_bypassed boolean DEFAULT false NOT NULL,
    countdown_colors jsonb,
    deletion_requested_at timestamp with time zone,
    terms_accepted_at timestamp with time zone,
    username_key character varying NOT NULL,
    tester_since timestamp with time zone,
    CONSTRAINT ck_users_email_normalized CHECK (((email)::text = lower(btrim((email)::text)))),
    CONSTRAINT ck_users_pending_email_normalized CHECK (((pending_email IS NULL) OR ((pending_email)::text = lower(btrim((pending_email)::text)))))
);

CREATE SEQUENCE users_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE users_id_seq OWNED BY users.id;

CREATE TABLE watch_events (
    id integer NOT NULL,
    media_item_id integer NOT NULL,
    season integer,
    episode integer,
    watched_at timestamp with time zone NOT NULL,
    rating integer,
    is_initial boolean,
    utc_offset_minutes smallint,
    date_origin dateorigin,
    provider_id integer,
    screen watchscreen,
    CONSTRAINT ck_watch_event_rating_range CHECK (((rating >= 1) AND (rating <= 100))),
    CONSTRAINT ck_watch_event_utc_offset_range CHECK (((utc_offset_minutes >= '-840'::integer) AND (utc_offset_minutes <= 840)))
);

CREATE SEQUENCE watch_events_id_seq
    AS integer
    START WITH 1
    INCREMENT BY 1
    NO MINVALUE
    NO MAXVALUE
    CACHE 1;

ALTER SEQUENCE watch_events_id_seq OWNED BY watch_events.id;

ALTER TABLE ONLY admin_devices ALTER COLUMN id SET DEFAULT nextval('admin_devices_id_seq'::regclass);

ALTER TABLE ONLY app_counters ALTER COLUMN id SET DEFAULT nextval('app_counters_id_seq'::regclass);

ALTER TABLE ONLY app_releases ALTER COLUMN id SET DEFAULT nextval('app_releases_id_seq'::regclass);

ALTER TABLE ONLY authenticator_recovery_codes ALTER COLUMN id SET DEFAULT nextval('authenticator_recovery_codes_id_seq'::regclass);

ALTER TABLE ONLY authors ALTER COLUMN id SET DEFAULT nextval('authors_id_seq'::regclass);

ALTER TABLE ONLY banned_ips ALTER COLUMN id SET DEFAULT nextval('banned_ips_id_seq'::regclass);

ALTER TABLE ONLY comment_likes ALTER COLUMN id SET DEFAULT nextval('comment_likes_id_seq'::regclass);

ALTER TABLE ONLY comment_reports ALTER COLUMN id SET DEFAULT nextval('comment_reports_id_seq'::regclass);

ALTER TABLE ONLY comments ALTER COLUMN id SET DEFAULT nextval('comments_id_seq'::regclass);

ALTER TABLE ONLY companies ALTER COLUMN id SET DEFAULT nextval('companies_id_seq'::regclass);

ALTER TABLE ONLY editions ALTER COLUMN id SET DEFAULT nextval('editions_id_seq'::regclass);

ALTER TABLE ONLY email_confirmation_codes ALTER COLUMN id SET DEFAULT nextval('email_confirmation_codes_id_seq'::regclass);

ALTER TABLE ONLY endpoint_stats ALTER COLUMN id SET DEFAULT nextval('endpoint_stats_id_seq'::regclass);

ALTER TABLE ONLY episode_custom_stills ALTER COLUMN id SET DEFAULT nextval('episode_custom_stills_id_seq'::regclass);

ALTER TABLE ONLY episode_rating_aggregates ALTER COLUMN id SET DEFAULT nextval('episode_rating_aggregates_id_seq'::regclass);

ALTER TABLE ONLY episode_watches ALTER COLUMN id SET DEFAULT nextval('episode_watches_id_seq'::regclass);

ALTER TABLE ONLY episodes ALTER COLUMN id SET DEFAULT nextval('episodes_id_seq'::regclass);

ALTER TABLE ONLY external_images ALTER COLUMN id SET DEFAULT nextval('external_images_id_seq'::regclass);

ALTER TABLE ONLY follows ALTER COLUMN id SET DEFAULT nextval('follows_id_seq'::regclass);

ALTER TABLE ONLY genres ALTER COLUMN id SET DEFAULT nextval('genres_id_seq'::regclass);

ALTER TABLE ONLY images ALTER COLUMN id SET DEFAULT nextval('images_id_seq'::regclass);

ALTER TABLE ONLY invite_codes ALTER COLUMN id SET DEFAULT nextval('invite_codes_id_seq'::regclass);

ALTER TABLE ONLY list_items ALTER COLUMN id SET DEFAULT nextval('list_items_id_seq'::regclass);

ALTER TABLE ONLY lists ALTER COLUMN id SET DEFAULT nextval('lists_id_seq'::regclass);

ALTER TABLE ONLY login_events ALTER COLUMN id SET DEFAULT nextval('login_events_id_seq'::regclass);

ALTER TABLE ONLY media_items ALTER COLUMN id SET DEFAULT nextval('media_items_id_seq'::regclass);

ALTER TABLE ONLY moderation_decision_reporters ALTER COLUMN id SET DEFAULT nextval('moderation_decision_reporters_id_seq'::regclass);

ALTER TABLE ONLY moderation_decisions ALTER COLUMN id SET DEFAULT nextval('moderation_decisions_id_seq'::regclass);

ALTER TABLE ONLY networks ALTER COLUMN id SET DEFAULT nextval('networks_id_seq'::regclass);

ALTER TABLE ONLY notifications ALTER COLUMN id SET DEFAULT nextval('notifications_id_seq'::regclass);

ALTER TABLE ONLY people ALTER COLUMN id SET DEFAULT nextval('people_id_seq'::regclass);

ALTER TABLE ONLY released_usernames ALTER COLUMN id SET DEFAULT nextval('released_usernames_id_seq'::regclass);

ALTER TABLE ONLY request_days ALTER COLUMN id SET DEFAULT nextval('request_days_id_seq'::regclass);

ALTER TABLE ONLY review_likes ALTER COLUMN id SET DEFAULT nextval('review_likes_id_seq'::regclass);

ALTER TABLE ONLY review_reports ALTER COLUMN id SET DEFAULT nextval('review_reports_id_seq'::regclass);

ALTER TABLE ONLY review_whitelist ALTER COLUMN id SET DEFAULT nextval('review_whitelist_id_seq'::regclass);

ALTER TABLE ONLY reviews ALTER COLUMN id SET DEFAULT nextval('reviews_id_seq'::regclass);

ALTER TABLE ONLY season_ratings ALTER COLUMN id SET DEFAULT nextval('season_ratings_id_seq'::regclass);

ALTER TABLE ONLY site_settings ALTER COLUMN id SET DEFAULT nextval('site_settings_id_seq'::regclass);

ALTER TABLE ONLY status_changes ALTER COLUMN id SET DEFAULT nextval('status_changes_id_seq'::regclass);

ALTER TABLE ONLY streaming_providers ALTER COLUMN id SET DEFAULT nextval('streaming_providers_id_seq'::regclass);

ALTER TABLE ONLY strikes ALTER COLUMN id SET DEFAULT nextval('strikes_id_seq'::regclass);

ALTER TABLE ONLY title_redirects ALTER COLUMN old_id SET DEFAULT nextval('title_redirects_old_id_seq'::regclass);

ALTER TABLE ONLY titles ALTER COLUMN id SET DEFAULT nextval('titles_id_seq'::regclass);

ALTER TABLE ONLY tmdb_cache ALTER COLUMN id SET DEFAULT nextval('tmdb_cache_id_seq'::regclass);

ALTER TABLE ONLY user_badges ALTER COLUMN id SET DEFAULT nextval('user_badges_id_seq'::regclass);

ALTER TABLE ONLY user_blocks ALTER COLUMN id SET DEFAULT nextval('user_blocks_id_seq'::regclass);

ALTER TABLE ONLY user_reports ALTER COLUMN id SET DEFAULT nextval('user_reports_id_seq'::regclass);

ALTER TABLE ONLY users ALTER COLUMN id SET DEFAULT nextval('users_id_seq'::regclass);

ALTER TABLE ONLY watch_events ALTER COLUMN id SET DEFAULT nextval('watch_events_id_seq'::regclass);

ALTER TABLE ONLY admin_accounts
    ADD CONSTRAINT admin_accounts_pkey PRIMARY KEY (user_id);

ALTER TABLE ONLY admin_devices
    ADD CONSTRAINT admin_devices_pkey PRIMARY KEY (id);

ALTER TABLE ONLY alembic_version
    ADD CONSTRAINT alembic_version_pkc PRIMARY KEY (version_num);

ALTER TABLE ONLY app_counters
    ADD CONSTRAINT app_counters_pkey PRIMARY KEY (id);

ALTER TABLE ONLY app_releases
    ADD CONSTRAINT app_releases_blake3_key UNIQUE (blake3);

ALTER TABLE ONLY app_releases
    ADD CONSTRAINT app_releases_pkey PRIMARY KEY (id);

ALTER TABLE ONLY app_releases
    ADD CONSTRAINT app_releases_sha256_key UNIQUE (sha256);

ALTER TABLE ONLY authenticator_recovery_codes
    ADD CONSTRAINT authenticator_recovery_codes_pkey PRIMARY KEY (id);

ALTER TABLE ONLY authors
    ADD CONSTRAINT authors_openlibrary_author_id_key UNIQUE (openlibrary_author_id);

ALTER TABLE ONLY authors
    ADD CONSTRAINT authors_pkey PRIMARY KEY (id);

ALTER TABLE ONLY banned_ips
    ADD CONSTRAINT banned_ips_pkey PRIMARY KEY (id);

ALTER TABLE ONLY comment_likes
    ADD CONSTRAINT comment_likes_pkey PRIMARY KEY (id);

ALTER TABLE ONLY comment_reports
    ADD CONSTRAINT comment_reports_pkey PRIMARY KEY (id);

ALTER TABLE ONLY comments
    ADD CONSTRAINT comments_pkey PRIMARY KEY (id);

ALTER TABLE ONLY companies
    ADD CONSTRAINT companies_pkey PRIMARY KEY (id);

ALTER TABLE ONLY editions
    ADD CONSTRAINT editions_isbn_13_key UNIQUE (isbn_13);

ALTER TABLE ONLY editions
    ADD CONSTRAINT editions_openlibrary_edition_id_key UNIQUE (openlibrary_edition_id);

ALTER TABLE ONLY editions
    ADD CONSTRAINT editions_pkey PRIMARY KEY (id);

ALTER TABLE ONLY email_confirmation_codes
    ADD CONSTRAINT email_confirmation_codes_pkey PRIMARY KEY (id);

ALTER TABLE ONLY endpoint_stats
    ADD CONSTRAINT endpoint_stats_pkey PRIMARY KEY (id);

ALTER TABLE ONLY episode_custom_stills
    ADD CONSTRAINT episode_custom_stills_pkey PRIMARY KEY (id);

ALTER TABLE ONLY episode_rating_aggregates
    ADD CONSTRAINT episode_rating_aggregates_pkey PRIMARY KEY (id);

ALTER TABLE ONLY episode_watches
    ADD CONSTRAINT episode_watches_pkey PRIMARY KEY (id);

ALTER TABLE ONLY episodes
    ADD CONSTRAINT episodes_pkey PRIMARY KEY (id);

ALTER TABLE ONLY export_jobs
    ADD CONSTRAINT export_jobs_pkey PRIMARY KEY (user_id);

ALTER TABLE ONLY external_images
    ADD CONSTRAINT external_images_pkey PRIMARY KEY (id);

ALTER TABLE ONLY follows
    ADD CONSTRAINT follows_pkey PRIMARY KEY (id);

ALTER TABLE ONLY genres
    ADD CONSTRAINT genres_pkey PRIMARY KEY (id);

ALTER TABLE ONLY images
    ADD CONSTRAINT images_pkey PRIMARY KEY (id);

ALTER TABLE ONLY import_jobs
    ADD CONSTRAINT import_jobs_pkey PRIMARY KEY (user_id, kind);

ALTER TABLE ONLY invite_codes
    ADD CONSTRAINT invite_codes_pkey PRIMARY KEY (id);

ALTER TABLE ONLY legal_notices
    ADD CONSTRAINT legal_notices_pkey PRIMARY KEY (user_id, document_date);

ALTER TABLE ONLY list_items
    ADD CONSTRAINT list_items_pkey PRIMARY KEY (id);

ALTER TABLE ONLY lists
    ADD CONSTRAINT lists_pkey PRIMARY KEY (id);

ALTER TABLE ONLY login_events
    ADD CONSTRAINT login_events_pkey PRIMARY KEY (id);

ALTER TABLE ONLY media_items
    ADD CONSTRAINT media_items_pkey PRIMARY KEY (id);

ALTER TABLE ONLY moderation_decision_reporters
    ADD CONSTRAINT moderation_decision_reporters_pkey PRIMARY KEY (id);

ALTER TABLE ONLY moderation_decisions
    ADD CONSTRAINT moderation_decisions_pkey PRIMARY KEY (id);

ALTER TABLE ONLY networks
    ADD CONSTRAINT networks_pkey PRIMARY KEY (id);

ALTER TABLE ONLY notifications
    ADD CONSTRAINT notifications_pkey PRIMARY KEY (id);

ALTER TABLE ONLY people
    ADD CONSTRAINT people_pkey PRIMARY KEY (id);

ALTER TABLE ONLY periodic_task_runs
    ADD CONSTRAINT periodic_task_runs_pkey PRIMARY KEY (task_key);

ALTER TABLE ONLY released_usernames
    ADD CONSTRAINT released_usernames_pkey PRIMARY KEY (id);

ALTER TABLE ONLY request_days
    ADD CONSTRAINT request_days_pkey PRIMARY KEY (id);

ALTER TABLE ONLY review_likes
    ADD CONSTRAINT review_likes_pkey PRIMARY KEY (id);

ALTER TABLE ONLY review_reports
    ADD CONSTRAINT review_reports_pkey PRIMARY KEY (id);

ALTER TABLE ONLY review_whitelist
    ADD CONSTRAINT review_whitelist_pkey PRIMARY KEY (id);

ALTER TABLE ONLY reviews
    ADD CONSTRAINT reviews_pkey PRIMARY KEY (id);

ALTER TABLE ONLY season_ratings
    ADD CONSTRAINT season_ratings_pkey PRIMARY KEY (id);

ALTER TABLE ONLY site_settings
    ADD CONSTRAINT site_settings_pkey PRIMARY KEY (id);

ALTER TABLE ONLY status_changes
    ADD CONSTRAINT status_changes_pkey PRIMARY KEY (id);

ALTER TABLE ONLY streaming_providers
    ADD CONSTRAINT streaming_providers_pkey PRIMARY KEY (id);

ALTER TABLE ONLY strikes
    ADD CONSTRAINT strikes_pkey PRIMARY KEY (id);

ALTER TABLE ONLY tester_invites
    ADD CONSTRAINT tester_invites_pkey PRIMARY KEY (email);

ALTER TABLE ONLY title_adaptations
    ADD CONSTRAINT title_adaptations_pkey PRIMARY KEY (source_title_id, adaptation_title_id);

ALTER TABLE ONLY title_authors
    ADD CONSTRAINT title_authors_pkey PRIMARY KEY (title_id, author_id);

ALTER TABLE ONLY title_companies
    ADD CONSTRAINT title_companies_pkey PRIMARY KEY (title_id, company_id);

ALTER TABLE ONLY title_countries
    ADD CONSTRAINT title_countries_pkey PRIMARY KEY (title_id, country_code);

ALTER TABLE ONLY title_genres
    ADD CONSTRAINT title_genres_pkey PRIMARY KEY (title_id, genre_id);

ALTER TABLE ONLY title_networks
    ADD CONSTRAINT title_networks_pkey PRIMARY KEY (title_id, network_id);

ALTER TABLE ONLY title_people
    ADD CONSTRAINT title_people_pkey PRIMARY KEY (title_id, person_id, role);

ALTER TABLE ONLY title_redirects
    ADD CONSTRAINT title_redirects_pkey PRIMARY KEY (old_id);

ALTER TABLE ONLY titles
    ADD CONSTRAINT titles_pkey PRIMARY KEY (id);

ALTER TABLE ONLY tmdb_cache
    ADD CONSTRAINT tmdb_cache_pkey PRIMARY KEY (id);

ALTER TABLE ONLY turnstile_widget_sessions
    ADD CONSTRAINT turnstile_widget_sessions_pkey PRIMARY KEY (id);

ALTER TABLE ONLY app_releases
    ADD CONSTRAINT uq_app_releases_platform_version UNIQUE (platform, version);

ALTER TABLE ONLY authenticator_recovery_codes
    ADD CONSTRAINT uq_authenticator_recovery_code UNIQUE (user_id, code_hash);

ALTER TABLE ONLY comment_likes
    ADD CONSTRAINT uq_comment_like UNIQUE (comment_id, user_id);

ALTER TABLE ONLY comment_reports
    ADD CONSTRAINT uq_comment_report UNIQUE (comment_id, user_id);

ALTER TABLE ONLY moderation_decision_reporters
    ADD CONSTRAINT uq_decision_reporter UNIQUE (decision_id, reporter_id);

ALTER TABLE ONLY endpoint_stats
    ADD CONSTRAINT uq_endpoint_stat UNIQUE NULLS NOT DISTINCT (method, path, user_id);

ALTER TABLE ONLY episodes
    ADD CONSTRAINT uq_episode_key UNIQUE (title_id, season, episode_number);

ALTER TABLE ONLY episode_rating_aggregates
    ADD CONSTRAINT uq_episode_rating_aggregate UNIQUE (title_id, season, episode);

ALTER TABLE ONLY external_images
    ADD CONSTRAINT uq_external_image UNIQUE (source, key);

ALTER TABLE ONLY follows
    ADD CONSTRAINT uq_follow_pair UNIQUE (follower_id, followed_id);

ALTER TABLE ONLY episode_watches
    ADD CONSTRAINT uq_item_episode UNIQUE (media_item_id, season, episode);

ALTER TABLE ONLY episode_custom_stills
    ADD CONSTRAINT uq_item_episode_custom_still UNIQUE (media_item_id, season, episode);

ALTER TABLE ONLY season_ratings
    ADD CONSTRAINT uq_item_season_rating UNIQUE (media_item_id, season);

ALTER TABLE ONLY list_items
    ADD CONSTRAINT uq_list_item UNIQUE (list_id, title_id);

ALTER TABLE ONLY notifications
    ADD CONSTRAINT uq_notification_event UNIQUE (user_id, media_item_id, season, episode, kind);

ALTER TABLE ONLY request_days
    ADD CONSTRAINT uq_request_day UNIQUE (user_id, day);

ALTER TABLE ONLY review_likes
    ADD CONSTRAINT uq_review_like UNIQUE (review_id, user_id);

ALTER TABLE ONLY review_reports
    ADD CONSTRAINT uq_review_report UNIQUE (review_id, reporter_id);

ALTER TABLE ONLY reviews
    ADD CONSTRAINT uq_review_user_title UNIQUE (user_id, title_id);

ALTER TABLE ONLY review_whitelist
    ADD CONSTRAINT uq_review_whitelist_user_id UNIQUE (user_id);

ALTER TABLE ONLY tmdb_cache
    ADD CONSTRAINT uq_tmdb_cache_key UNIQUE (title_id, kind, season, language);

ALTER TABLE ONLY user_badges
    ADD CONSTRAINT uq_user_badge_showcase UNIQUE (user_id, showcase_position);

ALTER TABLE ONLY user_badges
    ADD CONSTRAINT uq_user_badge_tier UNIQUE NULLS NOT DISTINCT (user_id, badge_code, title_id, tier);

ALTER TABLE ONLY user_blocks
    ADD CONSTRAINT uq_user_block_pair UNIQUE (blocker_id, blocked_id);

ALTER TABLE ONLY user_reports
    ADD CONSTRAINT uq_user_report UNIQUE (reported_user_id, reporter_id);

ALTER TABLE ONLY media_items
    ADD CONSTRAINT uq_user_title UNIQUE (user_id, title_id);

ALTER TABLE ONLY user_authenticators
    ADD CONSTRAINT user_authenticators_pkey PRIMARY KEY (user_id);

ALTER TABLE ONLY user_badges
    ADD CONSTRAINT user_badges_pkey PRIMARY KEY (id);

ALTER TABLE ONLY user_blocks
    ADD CONSTRAINT user_blocks_pkey PRIMARY KEY (id);

ALTER TABLE ONLY user_reports
    ADD CONSTRAINT user_reports_pkey PRIMARY KEY (id);

ALTER TABLE ONLY user_streaks
    ADD CONSTRAINT user_streaks_pkey PRIMARY KEY (user_id);

ALTER TABLE ONLY users
    ADD CONSTRAINT users_pkey PRIMARY KEY (id);

ALTER TABLE ONLY watch_events
    ADD CONSTRAINT watch_events_pkey PRIMARY KEY (id);

CREATE INDEX ix_admin_devices_user_id ON admin_devices USING btree (user_id);

CREATE UNIQUE INDEX ix_banned_ips_ip ON banned_ips USING btree (ip);

CREATE INDEX ix_comment_likes_user_id ON comment_likes USING btree (user_id);

CREATE INDEX ix_comment_reports_user_id ON comment_reports USING btree (user_id);

CREATE INDEX ix_comment_target ON comments USING btree (title_id, season, episode);

CREATE INDEX ix_comments_parent_id ON comments USING btree (parent_id);

CREATE INDEX ix_comments_user_id ON comments USING btree (user_id);

CREATE UNIQUE INDEX ix_companies_tmdb_id ON companies USING btree (tmdb_id);

CREATE INDEX ix_editions_title_id ON editions USING btree (title_id);

CREATE INDEX ix_email_confirmation_codes_user_id ON email_confirmation_codes USING btree (user_id);

CREATE INDEX ix_endpoint_stats_path ON endpoint_stats USING btree (path);

CREATE INDEX ix_endpoint_stats_user_id ON endpoint_stats USING btree (user_id);

CREATE INDEX ix_episode_custom_stills_still_image_id ON episode_custom_stills USING btree (still_image_id);

CREATE INDEX ix_episodes_air_date ON episodes USING btree (air_date);

CREATE INDEX ix_external_images_image_id ON external_images USING btree (image_id);

CREATE INDEX ix_follows_followed_id ON follows USING btree (followed_id);

CREATE UNIQUE INDEX ix_genres_name ON genres USING btree (name);

CREATE UNIQUE INDEX ix_images_hash ON images USING btree (hash);

CREATE UNIQUE INDEX ix_invite_codes_code ON invite_codes USING btree (code);

CREATE INDEX ix_invite_codes_created_by_user_id ON invite_codes USING btree (created_by_user_id);

CREATE INDEX ix_list_items_title_id ON list_items USING btree (title_id);

CREATE INDEX ix_lists_user_id ON lists USING btree (user_id);

CREATE INDEX ix_login_events_created_at ON login_events USING btree (created_at);

CREATE INDEX ix_login_events_user_id ON login_events USING btree (user_id);

CREATE INDEX ix_media_items_custom_backdrop_image_id ON media_items USING btree (custom_backdrop_image_id);

CREATE INDEX ix_media_items_custom_poster_image_id ON media_items USING btree (custom_poster_image_id);

CREATE INDEX ix_media_items_edition_id ON media_items USING btree (edition_id);

CREATE INDEX ix_media_items_title_id ON media_items USING btree (title_id);

CREATE INDEX ix_media_items_user_id_last_watched_at ON media_items USING btree (user_id, last_watched_at);

CREATE INDEX ix_media_items_user_id_status ON media_items USING btree (user_id, status);

CREATE INDEX ix_media_items_user_id_updated_at ON media_items USING btree (user_id, updated_at);

CREATE INDEX ix_moderation_decision_reporters_decision_id ON moderation_decision_reporters USING btree (decision_id);

CREATE INDEX ix_moderation_decision_reporters_reporter_id ON moderation_decision_reporters USING btree (reporter_id);

CREATE INDEX ix_moderation_decisions_created_at ON moderation_decisions USING btree (created_at);

CREATE INDEX ix_moderation_decisions_measure_ended_at ON moderation_decisions USING btree (measure_ended_at);

CREATE INDEX ix_moderation_decisions_user_id ON moderation_decisions USING btree (user_id);

CREATE UNIQUE INDEX ix_networks_tmdb_id ON networks USING btree (tmdb_id);

CREATE INDEX ix_notifications_media_item_id ON notifications USING btree (media_item_id);

CREATE INDEX ix_notifications_user_id_created_at ON notifications USING btree (user_id, created_at);

CREATE INDEX ix_notifications_user_id_read ON notifications USING btree (user_id, read);

CREATE UNIQUE INDEX ix_people_tmdb_id ON people USING btree (tmdb_id);

CREATE INDEX ix_released_usernames_released_at ON released_usernames USING btree (released_at);

CREATE INDEX ix_released_usernames_username ON released_usernames USING btree (username);

CREATE INDEX ix_released_usernames_username_key ON released_usernames USING btree (username_key);

CREATE INDEX ix_request_days_day ON request_days USING btree (day);

CREATE INDEX ix_review_likes_user_id ON review_likes USING btree (user_id);

CREATE INDEX ix_review_reports_reporter_id ON review_reports USING btree (reporter_id);

CREATE INDEX ix_review_whitelist_user_id ON review_whitelist USING btree (user_id);

CREATE INDEX ix_reviews_title_id ON reviews USING btree (title_id);

CREATE INDEX ix_status_changes_media_item_id_changed_at ON status_changes USING btree (media_item_id, changed_at);

CREATE UNIQUE INDEX ix_strikes_ip ON strikes USING btree (ip);

CREATE INDEX ix_title_adaptations_adaptation_title_id ON title_adaptations USING btree (adaptation_title_id);

CREATE INDEX ix_title_authors_author_id ON title_authors USING btree (author_id);

CREATE INDEX ix_title_companies_company_id ON title_companies USING btree (company_id);

CREATE INDEX ix_title_countries_country_code ON title_countries USING btree (country_code);

CREATE INDEX ix_title_genres_genre_id ON title_genres USING btree (genre_id);

CREATE INDEX ix_title_networks_network_id ON title_networks USING btree (network_id);

CREATE INDEX ix_title_people_person_id ON title_people USING btree (person_id);

CREATE INDEX ix_title_redirects_new_id ON title_redirects USING btree (new_id);

CREATE INDEX ix_user_badges_title_id ON user_badges USING btree (title_id);

CREATE INDEX ix_user_blocks_blocked_id ON user_blocks USING btree (blocked_id);

CREATE INDEX ix_user_reports_reporter_id ON user_reports USING btree (reporter_id);

CREATE INDEX ix_users_avatar_id ON users USING btree (avatar_id);

CREATE INDEX ix_users_background_id ON users USING btree (background_id);

CREATE INDEX ix_users_banned ON users USING btree (banned);

CREATE INDEX ix_users_deletion_requested_at ON users USING btree (deletion_requested_at);

CREATE UNIQUE INDEX ix_users_email ON users USING btree (email);

CREATE INDEX ix_users_email_confirmed ON users USING btree (email_confirmed);

CREATE INDEX ix_users_total_watch_minutes ON users USING btree (total_watch_minutes, created_at);

CREATE UNIQUE INDEX ix_users_username ON users USING btree (username);

CREATE UNIQUE INDEX ix_users_username_key ON users USING btree (username_key);

CREATE INDEX ix_watch_events_media_item_id ON watch_events USING btree (media_item_id);

CREATE UNIQUE INDEX uq_author_name_unlinked ON authors USING btree (name) WHERE (openlibrary_author_id IS NULL);

CREATE UNIQUE INDEX uq_title_key ON titles USING btree (media_type, title_key) WHERE (tmdb_id IS NULL);

CREATE UNIQUE INDEX uq_title_openlibrary ON titles USING btree (media_type, openlibrary_work_id) WHERE (openlibrary_work_id IS NOT NULL);

CREATE UNIQUE INDEX uq_title_tmdb ON titles USING btree (media_type, tmdb_id) WHERE (tmdb_id IS NOT NULL);

CREATE UNIQUE INDEX uq_title_tvdb ON titles USING btree (media_type, tvdb_id) WHERE (tvdb_id IS NOT NULL);

CREATE TRIGGER episode_watches_correction_delete AFTER DELETE ON episode_watches REFERENCING OLD TABLE AS old_watches FOR EACH STATEMENT EXECUTE FUNCTION trg_episode_watches_correction_delete();

CREATE TRIGGER episode_watches_correction_insert AFTER INSERT ON episode_watches REFERENCING NEW TABLE AS new_watches FOR EACH STATEMENT EXECUTE FUNCTION trg_episode_watches_correction_insert();

CREATE TRIGGER episode_watches_correction_update AFTER UPDATE ON episode_watches REFERENCING OLD TABLE AS old_watches NEW TABLE AS new_watches FOR EACH STATEMENT EXECUTE FUNCTION trg_episode_watches_correction_update();

CREATE TRIGGER episode_watches_rating_iud AFTER INSERT OR DELETE ON episode_watches FOR EACH ROW EXECUTE FUNCTION trg_episode_watches_rating();

CREATE TRIGGER episode_watches_rating_update AFTER UPDATE ON episode_watches FOR EACH ROW WHEN ((old.rating IS DISTINCT FROM new.rating)) EXECUTE FUNCTION trg_episode_watches_rating();

CREATE TRIGGER episodes_correction_iud AFTER INSERT OR DELETE ON episodes FOR EACH ROW EXECUTE FUNCTION trg_episodes_correction();

CREATE TRIGGER episodes_correction_update AFTER UPDATE OF runtime_minutes, season, episode_number, title_id ON episodes FOR EACH ROW WHEN (((old.runtime_minutes IS DISTINCT FROM new.runtime_minutes) OR (old.season IS DISTINCT FROM new.season) OR (old.episode_number IS DISTINCT FROM new.episode_number) OR (old.title_id IS DISTINCT FROM new.title_id))) EXECUTE FUNCTION trg_episodes_correction();

CREATE TRIGGER media_items_correction_delete BEFORE DELETE ON media_items FOR EACH ROW EXECUTE FUNCTION trg_media_items_correction_delete();

CREATE TRIGGER media_items_correction_relink AFTER UPDATE OF title_id ON media_items FOR EACH ROW WHEN ((old.title_id IS DISTINCT FROM new.title_id)) EXECUTE FUNCTION trg_media_items_correction_relink();

CREATE TRIGGER media_items_rating_iud AFTER INSERT OR DELETE ON media_items FOR EACH ROW EXECUTE FUNCTION trg_media_items_rating();

CREATE TRIGGER media_items_rating_update AFTER UPDATE ON media_items FOR EACH ROW WHEN (((old.rating IS DISTINCT FROM new.rating) OR (old.title_id IS DISTINCT FROM new.title_id))) EXECUTE FUNCTION trg_media_items_rating();

CREATE TRIGGER media_items_status_history_insert AFTER INSERT ON media_items FOR EACH ROW EXECUTE FUNCTION trg_media_items_status_history();

CREATE TRIGGER media_items_status_history_update AFTER UPDATE ON media_items FOR EACH ROW WHEN ((old.status IS DISTINCT FROM new.status)) EXECUTE FUNCTION trg_media_items_status_history();

CREATE TRIGGER media_items_watch_minutes_iud AFTER INSERT OR DELETE ON media_items FOR EACH ROW EXECUTE FUNCTION trg_media_items_watch_minutes();

CREATE TRIGGER media_items_watch_minutes_update AFTER UPDATE ON media_items FOR EACH ROW WHEN (((old.status IS DISTINCT FROM new.status) OR (old.episodes_watched IS DISTINCT FROM new.episodes_watched) OR (old.user_id IS DISTINCT FROM new.user_id) OR (old.title_id IS DISTINCT FROM new.title_id))) EXECUTE FUNCTION trg_media_items_watch_minutes();

CREATE TRIGGER titles_correction_update AFTER UPDATE OF runtime_minutes ON titles FOR EACH ROW WHEN ((old.runtime_minutes IS DISTINCT FROM new.runtime_minutes)) EXECUTE FUNCTION trg_titles_correction();

CREATE TRIGGER titles_watch_minutes_update AFTER UPDATE ON titles FOR EACH ROW WHEN (((old.runtime_minutes IS DISTINCT FROM new.runtime_minutes) OR (old.total_episodes IS DISTINCT FROM new.total_episodes))) EXECUTE FUNCTION trg_titles_watch_minutes();

CREATE TRIGGER users_count_iud AFTER INSERT OR DELETE ON users FOR EACH ROW EXECUTE FUNCTION trg_users_count();

CREATE TRIGGER users_counted_update AFTER UPDATE ON users FOR EACH ROW WHEN (((old.email_confirmed IS DISTINCT FROM new.email_confirmed) OR (old.banned IS DISTINCT FROM new.banned))) EXECUTE FUNCTION trg_users_counted();

CREATE TRIGGER users_ratings_banned_update AFTER UPDATE ON users FOR EACH ROW WHEN ((old.banned IS DISTINCT FROM new.banned)) EXECUTE FUNCTION trg_users_ratings_banned();

ALTER TABLE ONLY admin_accounts
    ADD CONSTRAINT admin_accounts_user_id_fkey FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE;

ALTER TABLE ONLY admin_devices
    ADD CONSTRAINT admin_devices_user_id_fkey FOREIGN KEY (user_id) REFERENCES admin_accounts(user_id) ON DELETE CASCADE;

ALTER TABLE ONLY authenticator_recovery_codes
    ADD CONSTRAINT authenticator_recovery_codes_user_id_fkey FOREIGN KEY (user_id) REFERENCES user_authenticators(user_id) ON DELETE CASCADE;

ALTER TABLE ONLY comment_likes
    ADD CONSTRAINT comment_likes_comment_id_fkey FOREIGN KEY (comment_id) REFERENCES comments(id);

ALTER TABLE ONLY comment_likes
    ADD CONSTRAINT comment_likes_user_id_fkey FOREIGN KEY (user_id) REFERENCES users(id);

ALTER TABLE ONLY comment_reports
    ADD CONSTRAINT comment_reports_comment_id_fkey FOREIGN KEY (comment_id) REFERENCES comments(id);

ALTER TABLE ONLY comment_reports
    ADD CONSTRAINT comment_reports_user_id_fkey FOREIGN KEY (user_id) REFERENCES users(id);

ALTER TABLE ONLY comments
    ADD CONSTRAINT comments_user_id_fkey FOREIGN KEY (user_id) REFERENCES users(id);

ALTER TABLE ONLY editions
    ADD CONSTRAINT editions_title_id_fkey FOREIGN KEY (title_id) REFERENCES titles(id) ON DELETE CASCADE;

ALTER TABLE ONLY email_confirmation_codes
    ADD CONSTRAINT email_confirmation_codes_user_id_fkey FOREIGN KEY (user_id) REFERENCES users(id);

ALTER TABLE ONLY endpoint_stats
    ADD CONSTRAINT endpoint_stats_user_id_fkey FOREIGN KEY (user_id) REFERENCES users(id);

ALTER TABLE ONLY episode_custom_stills
    ADD CONSTRAINT episode_custom_stills_media_item_id_fkey FOREIGN KEY (media_item_id) REFERENCES media_items(id);

ALTER TABLE ONLY episode_custom_stills
    ADD CONSTRAINT episode_custom_stills_still_image_id_fkey FOREIGN KEY (still_image_id) REFERENCES images(id);

ALTER TABLE ONLY episode_rating_aggregates
    ADD CONSTRAINT episode_rating_aggregates_title_id_fkey FOREIGN KEY (title_id) REFERENCES titles(id);

ALTER TABLE ONLY episode_watches
    ADD CONSTRAINT episode_watches_media_item_id_fkey FOREIGN KEY (media_item_id) REFERENCES media_items(id);

ALTER TABLE ONLY episode_watches
    ADD CONSTRAINT episode_watches_provider_id_fkey FOREIGN KEY (provider_id) REFERENCES streaming_providers(id);

ALTER TABLE ONLY episodes
    ADD CONSTRAINT episodes_title_id_fkey FOREIGN KEY (title_id) REFERENCES titles(id);

ALTER TABLE ONLY export_jobs
    ADD CONSTRAINT export_jobs_user_id_fkey FOREIGN KEY (user_id) REFERENCES users(id);

ALTER TABLE ONLY external_images
    ADD CONSTRAINT external_images_image_id_fkey FOREIGN KEY (image_id) REFERENCES images(id);

ALTER TABLE ONLY comments
    ADD CONSTRAINT fk_comments_parent_id_comments FOREIGN KEY (parent_id) REFERENCES comments(id);

ALTER TABLE ONLY comments
    ADD CONSTRAINT fk_comments_title_id_titles FOREIGN KEY (title_id) REFERENCES titles(id);

ALTER TABLE ONLY media_items
    ADD CONSTRAINT fk_media_items_custom_backdrop_image FOREIGN KEY (custom_backdrop_image_id) REFERENCES images(id);

ALTER TABLE ONLY media_items
    ADD CONSTRAINT fk_media_items_custom_poster_image FOREIGN KEY (custom_poster_image_id) REFERENCES images(id);

ALTER TABLE ONLY media_items
    ADD CONSTRAINT fk_media_items_title_id_titles FOREIGN KEY (title_id) REFERENCES titles(id);

ALTER TABLE ONLY users
    ADD CONSTRAINT fk_users_avatar_id_images FOREIGN KEY (avatar_id) REFERENCES images(id);

ALTER TABLE ONLY users
    ADD CONSTRAINT fk_users_background_id_images FOREIGN KEY (background_id) REFERENCES images(id);

ALTER TABLE ONLY follows
    ADD CONSTRAINT follows_followed_id_fkey FOREIGN KEY (followed_id) REFERENCES users(id);

ALTER TABLE ONLY follows
    ADD CONSTRAINT follows_follower_id_fkey FOREIGN KEY (follower_id) REFERENCES users(id);

ALTER TABLE ONLY import_jobs
    ADD CONSTRAINT import_jobs_user_id_fkey FOREIGN KEY (user_id) REFERENCES users(id);

ALTER TABLE ONLY invite_codes
    ADD CONSTRAINT invite_codes_created_by_user_id_fkey FOREIGN KEY (created_by_user_id) REFERENCES users(id);

ALTER TABLE ONLY legal_notices
    ADD CONSTRAINT legal_notices_user_id_fkey FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE;

ALTER TABLE ONLY list_items
    ADD CONSTRAINT list_items_list_id_fkey FOREIGN KEY (list_id) REFERENCES lists(id);

ALTER TABLE ONLY list_items
    ADD CONSTRAINT list_items_title_id_fkey FOREIGN KEY (title_id) REFERENCES titles(id);

ALTER TABLE ONLY lists
    ADD CONSTRAINT lists_user_id_fkey FOREIGN KEY (user_id) REFERENCES users(id);

ALTER TABLE ONLY login_events
    ADD CONSTRAINT login_events_user_id_fkey FOREIGN KEY (user_id) REFERENCES users(id);

ALTER TABLE ONLY media_items
    ADD CONSTRAINT media_items_edition_id_fkey FOREIGN KEY (edition_id) REFERENCES editions(id) ON DELETE SET NULL;

ALTER TABLE ONLY media_items
    ADD CONSTRAINT media_items_user_id_fkey FOREIGN KEY (user_id) REFERENCES users(id);

ALTER TABLE ONLY moderation_decision_reporters
    ADD CONSTRAINT moderation_decision_reporters_decision_id_fkey FOREIGN KEY (decision_id) REFERENCES moderation_decisions(id) ON DELETE CASCADE;

ALTER TABLE ONLY moderation_decision_reporters
    ADD CONSTRAINT moderation_decision_reporters_reporter_id_fkey FOREIGN KEY (reporter_id) REFERENCES users(id) ON DELETE CASCADE;

ALTER TABLE ONLY moderation_decisions
    ADD CONSTRAINT moderation_decisions_user_id_fkey FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE SET NULL;

ALTER TABLE ONLY notifications
    ADD CONSTRAINT notifications_media_item_id_fkey FOREIGN KEY (media_item_id) REFERENCES media_items(id);

ALTER TABLE ONLY notifications
    ADD CONSTRAINT notifications_user_id_fkey FOREIGN KEY (user_id) REFERENCES users(id);

ALTER TABLE ONLY request_days
    ADD CONSTRAINT request_days_user_id_fkey FOREIGN KEY (user_id) REFERENCES users(id);

ALTER TABLE ONLY review_likes
    ADD CONSTRAINT review_likes_review_id_fkey FOREIGN KEY (review_id) REFERENCES reviews(id);

ALTER TABLE ONLY review_likes
    ADD CONSTRAINT review_likes_user_id_fkey FOREIGN KEY (user_id) REFERENCES users(id);

ALTER TABLE ONLY review_reports
    ADD CONSTRAINT review_reports_reporter_id_fkey FOREIGN KEY (reporter_id) REFERENCES users(id);

ALTER TABLE ONLY review_reports
    ADD CONSTRAINT review_reports_review_id_fkey FOREIGN KEY (review_id) REFERENCES reviews(id);

ALTER TABLE ONLY review_whitelist
    ADD CONSTRAINT review_whitelist_user_id_fkey FOREIGN KEY (user_id) REFERENCES users(id);

ALTER TABLE ONLY reviews
    ADD CONSTRAINT reviews_title_id_fkey FOREIGN KEY (title_id) REFERENCES titles(id);

ALTER TABLE ONLY reviews
    ADD CONSTRAINT reviews_user_id_fkey FOREIGN KEY (user_id) REFERENCES users(id);

ALTER TABLE ONLY season_ratings
    ADD CONSTRAINT season_ratings_media_item_id_fkey FOREIGN KEY (media_item_id) REFERENCES media_items(id);

ALTER TABLE ONLY status_changes
    ADD CONSTRAINT status_changes_media_item_id_fkey FOREIGN KEY (media_item_id) REFERENCES media_items(id) ON DELETE CASCADE;

ALTER TABLE ONLY title_adaptations
    ADD CONSTRAINT title_adaptations_adaptation_title_id_fkey FOREIGN KEY (adaptation_title_id) REFERENCES titles(id) ON DELETE CASCADE;

ALTER TABLE ONLY title_adaptations
    ADD CONSTRAINT title_adaptations_source_title_id_fkey FOREIGN KEY (source_title_id) REFERENCES titles(id) ON DELETE CASCADE;

ALTER TABLE ONLY title_authors
    ADD CONSTRAINT title_authors_author_id_fkey FOREIGN KEY (author_id) REFERENCES authors(id);

ALTER TABLE ONLY title_authors
    ADD CONSTRAINT title_authors_title_id_fkey FOREIGN KEY (title_id) REFERENCES titles(id) ON DELETE CASCADE;

ALTER TABLE ONLY title_companies
    ADD CONSTRAINT title_companies_company_id_fkey FOREIGN KEY (company_id) REFERENCES companies(id);

ALTER TABLE ONLY title_companies
    ADD CONSTRAINT title_companies_title_id_fkey FOREIGN KEY (title_id) REFERENCES titles(id);

ALTER TABLE ONLY title_countries
    ADD CONSTRAINT title_countries_title_id_fkey FOREIGN KEY (title_id) REFERENCES titles(id);

ALTER TABLE ONLY title_genres
    ADD CONSTRAINT title_genres_genre_id_fkey FOREIGN KEY (genre_id) REFERENCES genres(id);

ALTER TABLE ONLY title_genres
    ADD CONSTRAINT title_genres_title_id_fkey FOREIGN KEY (title_id) REFERENCES titles(id);

ALTER TABLE ONLY title_networks
    ADD CONSTRAINT title_networks_network_id_fkey FOREIGN KEY (network_id) REFERENCES networks(id);

ALTER TABLE ONLY title_networks
    ADD CONSTRAINT title_networks_title_id_fkey FOREIGN KEY (title_id) REFERENCES titles(id);

ALTER TABLE ONLY title_people
    ADD CONSTRAINT title_people_person_id_fkey FOREIGN KEY (person_id) REFERENCES people(id);

ALTER TABLE ONLY title_people
    ADD CONSTRAINT title_people_title_id_fkey FOREIGN KEY (title_id) REFERENCES titles(id);

ALTER TABLE ONLY title_redirects
    ADD CONSTRAINT title_redirects_new_id_fkey FOREIGN KEY (new_id) REFERENCES titles(id) ON DELETE CASCADE;

ALTER TABLE ONLY tmdb_cache
    ADD CONSTRAINT tmdb_cache_title_id_fkey FOREIGN KEY (title_id) REFERENCES titles(id);

ALTER TABLE ONLY user_authenticators
    ADD CONSTRAINT user_authenticators_user_id_fkey FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE;

ALTER TABLE ONLY user_badges
    ADD CONSTRAINT user_badges_title_id_fkey FOREIGN KEY (title_id) REFERENCES titles(id) ON DELETE CASCADE;

ALTER TABLE ONLY user_badges
    ADD CONSTRAINT user_badges_user_id_fkey FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE;

ALTER TABLE ONLY user_blocks
    ADD CONSTRAINT user_blocks_blocked_id_fkey FOREIGN KEY (blocked_id) REFERENCES users(id);

ALTER TABLE ONLY user_blocks
    ADD CONSTRAINT user_blocks_blocker_id_fkey FOREIGN KEY (blocker_id) REFERENCES users(id);

ALTER TABLE ONLY user_reports
    ADD CONSTRAINT user_reports_reported_user_id_fkey FOREIGN KEY (reported_user_id) REFERENCES users(id);

ALTER TABLE ONLY user_reports
    ADD CONSTRAINT user_reports_reporter_id_fkey FOREIGN KEY (reporter_id) REFERENCES users(id);

ALTER TABLE ONLY user_streaks
    ADD CONSTRAINT user_streaks_user_id_fkey FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE;

ALTER TABLE ONLY watch_events
    ADD CONSTRAINT watch_events_media_item_id_fkey FOREIGN KEY (media_item_id) REFERENCES media_items(id);

ALTER TABLE ONLY watch_events
    ADD CONSTRAINT watch_events_provider_id_fkey FOREIGN KEY (provider_id) REFERENCES streaming_providers(id);

INSERT INTO app_counters (id, total_users) VALUES (1, 0);

INSERT INTO streaming_providers (id, name, logo_path) VALUES (1000002, 'Disc', NULL);
INSERT INTO streaming_providers (id, name, logo_path) VALUES (1000003, 'File', NULL);
INSERT INTO streaming_providers (id, name, logo_path) VALUES (1000008, 'Other', NULL);

SELECT pg_catalog.setval('app_counters_id_seq', 1, false);

SELECT pg_catalog.setval('streaming_providers_id_seq', 1, false);
