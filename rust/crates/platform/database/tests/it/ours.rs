/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/27 16:51:20.378809
+ Revised: 	2026/12/27 18:04:53.592077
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
