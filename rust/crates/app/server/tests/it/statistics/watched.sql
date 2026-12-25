/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:04:19.129264
+ Revised: 	2026/12/25 17:25:00.197166
*/

-- A library of account 1 with every case the statistics tell apart, all of long ago.
INSERT INTO titles (id, media_type, title, runtime_minutes, total_episodes, page_count, poster_url,
    created_at, updated_at) VALUES
    (1, 'film', 'The Amber Tide', NULL, NULL, NULL, 'p', now(), now()),
    (2, 'film', 'A Film of No Length', 0, NULL, NULL, NULL, now(), now()),
    (3, 'film', 'Not Yet Seen', 90, NULL, NULL, NULL, now(), now()),
    (4, 'tv_show', 'Larkhollow', 30, 20, NULL, 'p', now(), now()),
    (5, 'tv_show', 'Wholly Seen', NULL, 10, NULL, NULL, now(), now()),
    (6, 'tv_show', 'Never Begun', 45, 8, NULL, 'p', now(), now()),
    (7, 'tv_show', 'As Much As Larkhollow', 20, 8, NULL, '', now(), now()),
    (8, 'book', 'Paper Harbour', NULL, NULL, 300, NULL, now(), now()),
    (9, 'book', 'Half Read', NULL, NULL, 500, NULL, now(), now());
INSERT INTO genres (id, name) VALUES (1, 'Drama'), (2, 'Adventure'), (3, 'Comedy');
INSERT INTO title_genres (title_id, genre_id) VALUES (1, 1), (1, 3), (4, 2), (4, 1), (5, 3), (8, 2);
INSERT INTO images (id, hash, size_bytes, created_at) VALUES (3, 'own-poster', 1, now());
INSERT INTO media_items (id, user_id, title_id, status, rating, is_favorite, episodes_watched,
    pages_read, edition_pages, custom_poster_image_id, created_at, updated_at) VALUES
    (1, 1, 1, 'completed', 80, true, 0, 0, NULL, NULL, now(), now()),
    (2, 1, 2, 'completed', 65, false, 0, 0, NULL, NULL, now(), now()),
    (3, 1, 3, 'want_to_watch', NULL, false, 0, 0, NULL, NULL, now(), now()),
    (4, 1, 4, 'watching', 100, true, 3, 0, NULL, 3, now(), now()),
    (5, 1, 5, 'completed', 1, false, 0, 0, NULL, NULL, now(), now()),
    (6, 1, 6, 'want_to_watch', NULL, false, 0, 0, NULL, NULL, now(), now()),
    (7, 1, 7, 'watching', NULL, false, 3, 0, NULL, NULL, now(), now()),
    (8, 1, 8, 'completed', 90, false, 0, 300, 320, NULL, now(), now()),
    (9, 1, 9, 'watching', NULL, false, 0, 120, NULL, NULL, now(), now());
INSERT INTO episodes (title_id, season, episode_number, runtime_minutes, updated_at) VALUES
    (4, 1, 1, 61, now()), (4, 1, 2, 25, now()), (4, 1, 3, NULL, now());
INSERT INTO episode_watches (media_item_id, season, episode, watched_at, utc_offset_minutes,
    date_origin) VALUES
    (4, 1, 1, '2019-03-01T23:30:00Z', 60, 'marked'),
    (4, 1, 2, '2019-03-03T12:00:00Z', NULL, NULL),
    (4, 1, 3, '2019-03-04T23:00:00Z', NULL, 'edited'),
    (7, 1, 1, '2019-03-10T20:00:00Z', -300, 'imported'),
    (7, 1, 2, '2019-03-11T20:00:00Z', 0, 'bulk'),
    (7, 1, 3, '2019-03-12T20:00:00Z', 0, 'assumed');
INSERT INTO watch_events (media_item_id, season, episode, watched_at, utc_offset_minutes,
    date_origin, is_initial) VALUES
    (1, NULL, NULL, '2019-03-05T10:00:00Z', NULL, 'marked', true),
    (3, NULL, NULL, '2019-03-20T10:00:00Z', NULL, 'marked', true),
    (8, NULL, NULL, '2019-04-02T08:00:00Z', NULL, 'marked', true),
    (8, NULL, NULL, '2019-04-03T08:00:00Z', NULL, 'marked', false),
    (8, NULL, NULL, '2019-04-09T08:00:00Z', NULL, 'bulk', false),
    (9, NULL, NULL, '2019-05-01T08:00:00Z', NULL, 'marked', true),
    (4, 1, 1, '2019-03-01T23:30:00Z', 60, 'marked', true);
