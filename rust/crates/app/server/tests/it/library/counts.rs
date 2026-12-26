/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/26 18:36:25.334537
+ Revised: 	2026/12/26 19:24:45.578680
*/

//! How many episodes were shown and how many are left, in every answer that has an entry.

use serde_json::{Value, json};

use super::{read, token};
use crate::around::nobody;
use crate::running::Running;

/// What account 1 has, each entry with the number of its title. Every series but the last two has
/// three regular episodes that were shown, two still to come and one without a day.
const LIBRARY: &str = "INSERT INTO titles (id, media_type, title, total_episodes, page_count,
        created_at, updated_at)
    VALUES (1, 'tv_show', 'Airing', 6, NULL, now(), now()),
        (2, 'tv_show', 'With specials', 6, NULL, now(), now()),
        (3, 'tv_show', 'Counted by hand', 6, NULL, now(), now()),
        (4, 'tv_show', 'Finished', 6, NULL, now(), now()),
        (5, 'tv_show', 'Unknown episodes', 6, NULL, now(), now()),
        (6, 'tv_show', 'Specials only', NULL, NULL, now(), now()),
        (7, 'film', 'A film', NULL, NULL, now(), now()),
        (8, 'book', 'A book', NULL, 320, now(), now()),
        (9, 'book', 'Another edition', NULL, 320, now(), now());
    INSERT INTO episodes (title_id, season, episode_number, air_date, updated_at)
    SELECT id, season, number, day::date, now() FROM generate_series(1, 4) AS id, (VALUES
        (0, 1, '2020-01-01'), (0, 2, '2020-01-01'), (1, 1, '2020-01-01'), (1, 2, '2020-01-08'),
        (2, 1, '2020-02-01'), (2, 2, '2900-01-01'), (2, 3, NULL), (3, 1, '2900-01-01')
    ) AS one (season, number, day);
    INSERT INTO episodes (title_id, season, episode_number, air_date, updated_at)
    VALUES (6, 0, 1, '2020-01-01', now());
    INSERT INTO editions (id, title_id, openlibrary_edition_id, page_count)
    VALUES (1, 9, 'OL1M', 200);
    INSERT INTO media_items (id, user_id, title_id, status, episodes_watched, pages_read,
        edition_id, is_favorite, created_at, updated_at)
    SELECT id, 1, id, status::watchstatus, watched, pages, edition, false, now(), now() FROM (VALUES
        (1, 'watching', 1, 0, NULL::int), (2, 'watching', 3, 0, NULL), (3, 'paused', 2, 0, NULL),
        (4, 'completed', 0, 0, NULL), (5, 'watching', 4, 0, NULL), (6, 'watching', 1, 0, NULL),
        (7, 'completed', 0, 0, NULL), (8, 'watching', 0, 12, NULL), (9, 'watching', 0, 12, 1)
    ) AS one (id, status, watched, pages, edition);
    INSERT INTO episode_watches (media_item_id, season, episode, watched_at)
    VALUES (1, 1, 1, now()), (2, 0, 1, now()), (2, 0, 2, now()), (2, 1, 1, now()),
        (6, 0, 1, now());
    INSERT INTO follows (follower_id, followed_id, created_at) VALUES (2, 1, now());";

/// Some fields of every row, by the number its entry goes by there.
fn rows(list: &Value, id: &str, fields: [&str; 2]) -> Vec<Value> {
    let list = list.as_array().expect("a list");
    let mut rows: Vec<Value> = list
        .iter()
        .map(|row| json!([row[id], row[fields[0]], row[fields[1]]]))
        .collect();
    rows.sort_by_key(|row| row[0].as_i64());
    rows
}

#[tokio::test]
async fn every_answer_counts_only_what_was_shown() {
    let server = Running::beside(nobody(), LIBRARY).await;
    let expected = [
        json!([1, 3, 2]),
        json!([2, 3, 2]),
        json!([3, 3, 1]),
        json!([4, 3, 0]),
        json!([5, null, null]),
        json!([6, null, null]),
        json!([7, null, null]),
        json!([8, null, null]),
        json!([9, null, null]),
    ];
    let counts = ["episodes_aired", "episodes_left"];
    for (call, user, id) in [
        ("GET /media", 1, "id"),
        ("GET /media/keys", 1, "entry_id"),
        ("GET /users/1/media", 2, "id"),
        ("GET /feed", 2, "item_id"),
    ] {
        let answer = server.ask(call, &token(user), "").await;
        assert_eq!(rows(&read(&answer.body), id, counts), expected, "{call}");
    }
    let one = read(&server.ask("GET /media/1", &token(1), "").await.body);
    assert_eq!(
        (&one["episodes_left"], &one["total_episodes"]),
        (&json!(2), &json!(6))
    );
    server.stop().await.remove().await;
}

#[tokio::test]
async fn the_keys_say_how_far_someone_is_in_a_book() {
    let server = Running::beside(nobody(), LIBRARY).await;
    let keys = read(&server.ask("GET /media/keys", &token(1), "").await.body);
    let pages = rows(&keys, "entry_id", ["pages_read", "pages_total"]);
    let not_books = (1..=7).map(|id| json!([id, null, null]));
    let books = [json!([8, 12, 320]), json!([9, 12, 200])];
    assert_eq!(pages, not_books.chain(books).collect::<Vec<_>>());
    let statuses = rows(&keys, "entry_id", ["status", "media_type"]);
    assert_eq!(statuses[2], json!([3, "paused", "tv_show"]));
    server.stop().await.remove().await;
}
