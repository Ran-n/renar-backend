/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/27 21:29:42.847005
+ Revised: 	2026/12/28 15:01:07.782730
*/

//! Writing down whose badges are due, while others write to the same accounts, and finding what a
//! catalogue changed since.

use std::time::Duration;

use renar_test_database::TestSchema;

use crate::{done, made, until_one_waits_for};

const WATCHED: &str = "INSERT INTO users (id, username, username_key, email, password_hash, created_at)
        VALUES (1, 'ana', 'ana', 'ana@example.com', 'x', now()),
            (2, 'bea', 'bea', 'bea@example.com', 'x', now());
    INSERT INTO titles (id, media_type, title, created_at, updated_at)
        VALUES (1, 'film', 'One', now(), now()), (2, 'film', 'Two', now(), now());
    INSERT INTO media_items (id, user_id, title_id, status, episodes_watched, is_favorite, created_at,
        updated_at) VALUES (1, 1, 1, 'watching', 0, false, now(), now());
    INSERT INTO watch_events (id, media_item_id, watched_at, date_origin)
        VALUES (7, 1, now(), 'marked'), (8, 1, now(), 'marked');
    DELETE FROM badge_dues;";
const MINUTES: &str = "UPDATE users SET total_watch_minutes = total_watch_minutes + 1 WHERE id = 1";

/// One request writes a watch and then the account, another the account and then a watch.
async fn interleaved(schema: &TestSchema, watch: &str) {
    let mut one = schema.stay(&format!("BEGIN; {watch}")).await;
    let mut other = schema.stay("SELECT 1").await;
    let add = "INSERT INTO watch_events (media_item_id, watched_at, date_origin)
        VALUES (1, now(), 'marked')";
    let begin_with_the_account = format!("BEGIN; {MINUTES}; {add}; COMMIT");
    let end_with_it = async {
        // The other one is at its first wait by then.
        until_one_waits_for(schema, "users").await;
        one.tries(&format!("{MINUTES}; COMMIT")).await
    };
    let done = tokio::join!(other.tries(&begin_with_the_account), end_with_it);
    assert_eq!(done, (true, true), "{watch}");
}

#[tokio::test]
async fn whoever_writes_a_watch_holds_the_account_first() {
    let (schema, database) = made().await;
    schema.run(WATCHED).await;
    for watch in [
        "INSERT INTO watch_events (media_item_id, watched_at, date_origin)
            VALUES (1, now(), 'marked')",
        "UPDATE watch_events SET watched_at = '2020-01-01Z' WHERE id = 7",
        "UPDATE media_items SET title_id = 2 WHERE id = 1",
        "DELETE FROM watch_events WHERE id = 8",
    ] {
        interleaved(&schema, watch).await;
    }
    let minutes = "SELECT total_watch_minutes::text FROM users WHERE id = 1";
    assert_eq!(schema.lines(minutes).await, ["8"]);
    done((schema, database)).await;
}

/// 20,000 entries, and as many titles that changed long ago; three did just now.
const MANY: &str = "INSERT INTO titles (id, media_type, title, created_at, updated_at)
        SELECT n, 'film', 'T' || n, now(), now() FROM generate_series(1001, 41000) n;
    INSERT INTO media_items (id, user_id, title_id, status, episodes_watched, is_favorite, created_at,
        updated_at) SELECT n, 2, n, 'completed', 0, false, now(), now() FROM generate_series(1001, 21000) n;
    INSERT INTO title_fact_changes (title_id, changed_at)
        SELECT n, now() - CASE WHEN n > 40997 THEN interval '1 minute' ELSE interval '9 days' END
        FROM generate_series(1001, 41000) n;
    ANALYZE media_items; ANALYZE title_fact_changes;";

#[tokio::test]
async fn what_changed_lately_is_looked_at_not_the_library() {
    let (schema, database) = made().await;
    schema.run(&format!("{WATCHED}{MANY}")).await;
    let mut work = database.begin().await.expect("a transaction");
    let now = chrono::Utc::now();
    let day = chrono::TimeDelta::days(1);
    assert_eq!(work.has_changed_titles(2, now - day).await, Ok(false));
    assert_eq!(work.has_changed_titles(2, now - day * 10).await, Ok(true));
    drop(work);
    // The library of 20,000 isn't gone through: the changes are found by their day. What a connection counted is
    // seen once it is closed.
    database.close().await;
    let scans = "SELECT (idx_scan > 0)::text FROM pg_stat_user_indexes
        WHERE schemaname = current_schema() AND indexrelname = 'ix_title_fact_changes_changed_at'";
    for _ in 0..100 {
        if schema.lines(scans).await == ["true"] {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(schema.lines(scans).await, ["true"]);
    schema.remove().await;
}
