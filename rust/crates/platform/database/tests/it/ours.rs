/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/27 16:51:20.378809
+ Revised: 	2026/12/27 21:29:41.593910
*/

//! The changes made since the baseline, on a database that people used before.

use renar_platform_database::{History, SchemaError};
use renar_test_database::TestSchema;

use crate::{at_baseline, done, made_at_baseline};

/// A badge of 2020 of someone who watched one title twice in it, one once, one that has no poster and
/// one just after midnight of the next year on their own clock.
const USED: &str = "INSERT INTO users (id, username, username_key, email, password_hash, created_at)
    VALUES (1, 'ana', 'ana', 'ana@example.com', 'x', now()),
        (2, 'bea', 'bea', 'bea@example.com', 'x', now());
    INSERT INTO titles (id, media_type, title, poster_url, runtime_minutes, created_at, updated_at)
    VALUES (31, 'tv_show', 'Larkhollow', 'a.jpg', 30, now(), now()),
        (32, 'tv_show', 'Saltmarsh', 'b.jpg', 30, now(), now()),
        (33, 'tv_show', 'Barefaced', NULL, 30, now(), now()),
        (34, 'tv_show', 'Next year', 'd.jpg', 30, now(), now());
    INSERT INTO media_items (id, user_id, title_id, status, episodes_watched, is_favorite, created_at,
        updated_at)
    SELECT id, 1, id, 'watching', 1, false, now(), now() FROM titles;
    INSERT INTO media_items (id, user_id, title_id, status, episodes_watched, is_favorite, created_at,
        updated_at) VALUES (50, 2, 31, 'watching', 1, false, now(), now());
    INSERT INTO episode_watches (media_item_id, season, episode, watched_at, utc_offset_minutes)
    VALUES (31, 1, 1, '2020-02-01Z', NULL), (32, 1, 1, '2020-03-01Z', NULL),
        (32, 1, 2, '2020-03-02Z', NULL), (33, 1, 1, '2020-04-01Z', NULL),
        (34, 1, 1, '2020-12-31T23:30Z', 60);
    INSERT INTO user_badges (id, user_id, badge_code, tier, earned_at)
        VALUES (1, 1, 'year', 2020, '2021-01-01T12:00Z'), (2, 1, 'finale', 1, '2021-01-01Z');";
const TOTALS: &str = "SELECT id || ' ' || total_watch_minutes FROM users ORDER BY id";

#[tokio::test]
async fn what_was_there_is_counted_and_kept() {
    let (schema, database) = made_at_baseline().await;
    schema.run(USED).await;
    let totals = schema.lines(TOTALS).await;
    let made = database.migrate(History::OURS).await.expect("all of them");
    assert_eq!(made.len(), History::OURS.changes().len());
    assert_eq!(schema.lines(TOTALS).await, totals);
    let trackers = "SELECT title_id || ' ' || trackers FROM title_trackers ORDER BY 1";
    assert_eq!(
        schema.lines(trackers).await,
        ["31 2", "32 1", "33 1", "34 1"]
    );
    let pictured = "SELECT badge_id || ' ' || place || ' ' || title_id FROM user_badge_titles
        ORDER BY place";
    assert_eq!(schema.lines(pictured).await, ["1 1 32", "1 2 31"]);
    done((schema, database)).await;
}

/// Without the right to add an extension, whoever installs it is told what to run.
#[tokio::test]
async fn a_missing_extension_is_named_with_its_cure() {
    let (schema, database) = at_baseline(TestSchema::alone().await).await;
    let name = schema.name();
    let revoke = format!("REVOKE CREATE ON DATABASE {name} FROM CURRENT_USER");
    schema.run(&revoke).await;
    let refused = database.migrate(History::OURS).await;
    let Err(refused @ SchemaError::Migration("0002_name_search", _)) = refused else {
        panic!("it may not add it: {refused:?}")
    };
    let told = refused.to_string();
    assert!(told.contains("CREATE EXTENSION pg_trgm"), "{told}");
    assert_eq!(
        schema
            .lines("SELECT version_num FROM alembic_version")
            .await,
        ["6c1e8a3b5d92"]
    );
    done((schema, database)).await;
}

/// The indexes that may be made before the update, by the names the changes look for.
const BEFOREHAND: [&str; 7] = [
    "ix_users_ranking",
    "ix_users_username_parts",
    "ix_users_shortest_name",
    "ix_users_username_key_parts",
    "ix_media_items_title_id_id",
    "ix_watch_events_media_item_id_watched_at",
    "ix_episode_watches_media_item_id_watched_at",
];

/// `CREATE INDEX CONCURRENTLY` leaves an index that answers nothing when it fails, here because two
/// rows are the same.
#[tokio::test]
async fn an_index_that_failed_beforehand_is_made_again() {
    let (schema, database) = made_at_baseline().await;
    schema.run(USED).await;
    let mut session = schema.stay("SELECT 1").await;
    for name in BEFOREHAND {
        let make = format!("CREATE UNIQUE INDEX CONCURRENTLY {name} ON titles (media_type)");
        assert!(!session.tries(&make).await, "{name}");
    }
    let broken = "SELECT count(*)::text FROM pg_index i JOIN pg_class c ON c.oid = i.indexrelid
        WHERE NOT i.indisvalid AND c.relnamespace = current_schema()::regnamespace";
    assert_eq!(schema.lines(broken).await, ["7"]);
    database.migrate(History::OURS).await.expect("all of them");
    assert_eq!(schema.lines(broken).await, ["0"]);
    let there = format!(
        "SELECT count(*)::text FROM pg_indexes WHERE schemaname = current_schema()
            AND tablename <> 'titles' AND indexname IN ('{}')",
        BEFOREHAND.join("', '")
    );
    assert_eq!(schema.lines(&there).await, ["7"]);
    drop(session);
    done((schema, database)).await;
}

/// Imports of older versions left no date on what was dropped, paused or planned.
#[tokio::test]
async fn every_entry_says_when_it_was_last_watched() {
    let (schema, database) = made_at_baseline().await;
    schema.run(USED).await;
    let left = "UPDATE media_items SET status = 'dropped' WHERE id = 31;
        UPDATE media_items SET status = 'paused', last_watched_at = '2026-01-01Z' WHERE id = 32;
        UPDATE media_items SET status = 'want_to_watch' WHERE id = 33;
        DELETE FROM episode_watches WHERE media_item_id = 33;
        INSERT INTO watch_events (media_item_id, watched_at, rating, is_initial)
            VALUES (33, '2020-05-01Z', 80, true);";
    schema.run(left).await;
    database.migrate(History::OURS).await.expect("all of them");
    let dates = "SELECT id || ' ' || coalesce(extract(year FROM last_watched_at)::text, '-')
        FROM media_items WHERE user_id = 1 ORDER BY id";
    // What is in progress was dated all along, and a grade is no watch.
    assert_eq!(
        schema.lines(dates).await,
        ["31 2020", "32 2026", "33 -", "34 -"]
    );
    done((schema, database)).await;
}
