/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:07:02.399623
+ Revised: 	2026/12/25 17:25:00.156571
*/

-- Taps of account 1 that earn badges: a show seen as it aired to its end, another seen in one
-- sitting, a special, and watches that must not count.
INSERT INTO titles (id, media_type, title, show_status, created_at, updated_at) VALUES
    (20, 'tv_show', 'Larkhollow', 'Ended', now(), now()),
    (21, 'tv_show', 'Saltmarsh', 'Returning Series', now(), now()),
    (22, 'tv_show', 'Only Specials', 'Canceled', now(), now()),
    (23, 'film', 'The Amber Tide', NULL, now(), now());
INSERT INTO episodes (title_id, season, episode_number, air_date, updated_at)
    SELECT 20, 1, n, date '2021-01-01' + n - 1, now() FROM generate_series(1, 6) AS n;
INSERT INTO episodes (title_id, season, episode_number, updated_at)
    SELECT 21, 1, n, now() FROM generate_series(1, 12) AS n;
INSERT INTO episodes (title_id, season, episode_number, air_date, updated_at)
    VALUES (22, 0, 1, '2021-01-03', now());
INSERT INTO media_items (id, user_id, title_id, status, is_favorite, episodes_watched, created_at,
    updated_at)
    SELECT id, 1, id, 'watching', false, 0, now(), now() FROM titles WHERE id >= 20;
-- Each on the day after it aired, by a clock an hour ahead: still the air date's day after.
INSERT INTO watch_events (media_item_id, season, episode, watched_at, utc_offset_minutes,
    date_origin, is_initial)
    SELECT 20, 1, n, timestamptz '2021-01-01T23:30:00Z' + (n - 1) * interval '1 day', 60, 'marked',
        true FROM generate_series(1, 6) AS n;
-- Eleven in eleven hours, and the twelfth a day after the first.
INSERT INTO watch_events (media_item_id, season, episode, watched_at, date_origin, is_initial)
    SELECT 21, 1, n, timestamptz '2021-01-04T00:00:00Z' + (n - 1) * interval '1 hour', 'marked',
        true FROM generate_series(1, 11) AS n;
INSERT INTO watch_events (media_item_id, season, episode, watched_at, utc_offset_minutes,
    date_origin, is_initial) VALUES
    (21, 1, 12, '2021-01-05T00:30:00Z', NULL, 'marked', true),
    (22, 0, 1, '2021-01-03T20:00:00Z', NULL, 'marked', true),
    (23, NULL, NULL, '2021-01-08T12:00:00Z', NULL, 'marked', false),
    (23, NULL, NULL, '2021-01-09T12:00:00Z', NULL, 'marked', true),
    (23, NULL, NULL, '2021-01-10T12:00:00Z', NULL, 'edited', false),
    (23, NULL, NULL, '2019-12-31T12:00:00Z', NULL, 'marked', false);
