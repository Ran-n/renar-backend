/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/28 01:00:04.235561
+ Revised: 	2026/12/29 15:33:58.977511
*/

//! Numbers beyond four bytes.

use renar_platform_database::statistics::Due;

use crate::{done, made};

/// The next watch, event and change of a status have the last number that fits in four bytes.
const FAR: &str = "INSERT INTO users (id, username, username_key, email, password_hash, created_at)
        VALUES (1, 'ana', 'ana', 'ana@example.com', 'x', now());
    INSERT INTO titles (id, media_type, title, created_at, updated_at)
        VALUES (1, 'tv_show', 'Larkhollow', now(), now());
    INSERT INTO media_items (id, user_id, title_id, status, episodes_watched, is_favorite, created_at,
        updated_at) VALUES (1, 1, 1, 'watching', 0, false, now(), now());
    DELETE FROM badge_dues;
    SELECT setval('episode_watches_id_seq', 2147483646), setval('watch_events_id_seq', 2147483647),
        setval('status_changes_id_seq', 2147483646);
    INSERT INTO episode_watches (media_item_id, season, episode, watched_at, date_origin)
        SELECT 1, 1, n, now(), 'marked' FROM generate_series(1, 3) n;
    INSERT INTO watch_events (media_item_id, season, episode, watched_at, date_origin)
        SELECT 1, 1, n, now(), 'marked' FROM generate_series(1, 3) n;
    INSERT INTO status_changes (media_item_id, status, changed_at)
        SELECT 1, 'watching', now() FROM generate_series(1, 3) n;
    INSERT INTO endpoint_stats (user_id, method, path, count, last_at)
        VALUES (1, 'GET', '/a', 2147483647, now()), (NULL, 'GET', '/a', 2147483647, now());
    UPDATE endpoint_stats SET count = count + 1;";

#[tokio::test]
async fn watches_go_on_after_the_last_number_of_four_bytes() {
    let (schema, database) = made().await;
    schema.run(FAR).await;
    for table in ["episode_watches", "watch_events", "status_changes"] {
        let last = format!("SELECT (max(id) > 2147483647)::text FROM {table}");
        assert_eq!(schema.lines(&last).await, ["true"], "{table}");
    }
    let first = 2_147_483_648;
    let mut work = database.begin().await.expect("a transaction");
    let due = work.badge_due(1).await.expect("a look");
    assert_eq!(due.map(|waiting| waiting.due), Some(Due::Since(first)));
    let event = work.watch_event(1, first).await.expect("a look");
    assert_eq!(event.expect("an event").id, first);
    work.set_event_rating(first, Some(80))
        .await
        .expect("a grade");
    work.delete_event(first + 1).await.expect("it goes");
    assert_eq!(work.watch_event(1, first + 1).await, Ok(None));
    let usage = work.route_usage(("GET", "/a")).await.expect("a look");
    assert_eq!(usage.count, 4_294_967_296);
    drop(work);
    done((schema, database)).await;
}
