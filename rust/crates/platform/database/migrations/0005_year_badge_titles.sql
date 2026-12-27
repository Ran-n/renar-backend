/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/27 16:46:00.546251
+ Revised: 	2026/12/27 23:59:22.722629
*/

-- The titles in the picture of a year's badge, kept from when it is given: working them out read everything its owner ever
-- watched, each time someone looked at the shelf.
CREATE TABLE user_badge_titles (
    badge_id integer NOT NULL,
    place smallint NOT NULL,
    title_id integer NOT NULL,
    CONSTRAINT user_badge_titles_pkey PRIMARY KEY (badge_id, place),
    CONSTRAINT uq_user_badge_title UNIQUE (badge_id, title_id),
    CONSTRAINT ck_user_badge_title_place CHECK ((place >= 1)),
    CONSTRAINT user_badge_titles_badge_id_fkey FOREIGN KEY (badge_id) REFERENCES user_badges(id) ON DELETE CASCADE,
    CONSTRAINT user_badge_titles_title_id_fkey FOREIGN KEY (title_id) REFERENCES titles(id) ON DELETE CASCADE
);

CREATE INDEX ix_user_badge_titles_title_id ON user_badge_titles USING btree (title_id);

-- The titles with a poster that an account watched most in a year, by its own clock: every episode seen once and every film
-- finished. What only has a guessed date is left out, and so is a planned film, whose event is only its grade.
CREATE FUNCTION _most_watched(p_user_id integer, p_year integer, p_most integer)
    RETURNS TABLE (title_id integer, place bigint)
    LANGUAGE sql STABLE
    AS $$
    WITH seen AS (
        SELECT media_item_id, watched_at, utc_offset_minutes, date_origin, false AS is_whole FROM episode_watches
        UNION ALL
        SELECT media_item_id, watched_at, utc_offset_minutes, date_origin, true FROM watch_events
        WHERE season IS NULL AND episode IS NULL
    )
    SELECT mi.title_id, row_number() OVER (ORDER BY count(*) DESC, mi.title_id) AS place
    FROM seen JOIN media_items mi ON mi.id = seen.media_item_id
        JOIN titles t ON t.id = mi.title_id
    WHERE mi.user_id = p_user_id AND seen.date_origin IS DISTINCT FROM 'assumed'
        AND NOT (seen.is_whole AND mi.status = 'want_to_watch')
        AND coalesce(t.poster_url, '') <> ''
        AND extract(year FROM seen.watched_at AT TIME ZONE 'UTC'
            + make_interval(mins => coalesce(seen.utc_offset_minutes, 0))) = p_year
    GROUP BY mi.title_id ORDER BY place LIMIT p_most;
$$;

-- Its tier is the year.
CREATE FUNCTION _picture_year_badge(p_badge_id integer) RETURNS void
    LANGUAGE plpgsql
    AS $$
BEGIN
    DELETE FROM user_badge_titles WHERE badge_id = p_badge_id;
    INSERT INTO user_badge_titles (badge_id, place, title_id)
    SELECT p_badge_id, top.place, top.title_id
    FROM user_badges b CROSS JOIN LATERAL _most_watched(b.user_id, b.tier, 6) AS top
    WHERE b.id = p_badge_id;
END;
$$;

-- Whoever gives the badge: the server, or someone by hand.
CREATE FUNCTION trg_user_badges_year() RETURNS trigger
    LANGUAGE plpgsql
    AS $$
BEGIN
    PERFORM _picture_year_badge(NEW.id);
    RETURN NULL;
END;
$$;

CREATE TRIGGER user_badges_year AFTER INSERT ON user_badges FOR EACH ROW WHEN (new.badge_code = 'year')
    EXECUTE FUNCTION trg_user_badges_year();

SELECT _picture_year_badge(id) FROM user_badges WHERE badge_code = 'year';
