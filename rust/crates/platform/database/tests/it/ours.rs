/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/27 16:51:20.378809
+ Revised: 	2026/12/29 23:41:40.257518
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

/// Follows with a suspended account among them, calls, notices of episodes, and a book and a film
/// without an edition.
const DID: &str = "INSERT INTO users (id, username, username_key, email, password_hash, created_at, banned)
        VALUES (3, 'cai', 'cai', 'cai@example.com', 'x', now(), true);
    INSERT INTO follows (follower_id, followed_id, created_at)
        VALUES (1, 2, now()), (2, 1, now()), (3, 1, now()), (1, 3, now());
    INSERT INTO endpoint_stats (user_id, method, path, count, last_at)
        VALUES (1, 'GET', '/a', 2, now()), (NULL, 'GET', '/a', 3, now()), (2, 'GET', '/b', 4, now());
    INSERT INTO request_days (user_id, day, count) VALUES (1, current_date, 2);
    INSERT INTO notifications (user_id, media_item_id, kind, title, body, season, episode, read, created_at)
        VALUES (1, 31, 'new_episode', 'x', 'x', 1, 2, true, now()),
            (1, 32, 'new_episode', 'x', 'x', 1, 2, true, now() - interval '60 days');
    INSERT INTO titles (id, media_type, title, created_at, updated_at)
        VALUES (41, 'book', 'Unguessed', now(), now()), (42, 'film', 'No book', now(), now());
    INSERT INTO media_items (id, user_id, title_id, status, episodes_watched, is_favorite, created_at,
        updated_at) SELECT id, 2, id, 'watching', 0, false, now(), now() FROM titles WHERE id > 40;";

#[tokio::test]
async fn what_people_did_before_is_counted_once() {
    let (schema, database) = made_at_baseline().await;
    schema.run(USED).await;
    schema.run(DID).await;
    database.migrate(History::OURS).await.expect("all of them");
    for (query, expected) in [
        (
            "SELECT concat_ws(' ', user_id, followers, following) FROM follow_counts ORDER BY 1",
            &["1 1 1", "2 1 1", "3 1 1"][..],
        ),
        (
            "SELECT concat_ws(' ', path, count, callers) FROM endpoint_totals ORDER BY 1",
            &["/a 5 2", "/b 4 1"],
        ),
        (
            "SELECT concat_ws(' ', media_item_id, season, episode) FROM told_episodes",
            &["31 1 2"],
        ),
        ("SELECT media_item_id::text FROM unguessed_books", &["41"]),
        ("SELECT count::text FROM request_days", &["2"]),
    ] {
        assert_eq!(schema.lines(query).await, expected, "{query}");
    }
    let looked_at =
        "SELECT (reltuples >= 0)::text FROM pg_class WHERE oid = 'follow_counts'::regclass";
    assert_eq!(schema.lines(looked_at).await, ["true"]);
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
const BEFOREHAND: [&str; 11] = [
    "ix_users_ranking",
    "ix_users_username_parts",
    "ix_users_shortest_name",
    "ix_users_username_key_parts",
    "ix_media_items_title_id_id",
    "ix_follows_followed_id_created_at",
    "ix_follows_follower_id_created_at",
    "ix_comments_created_at",
    "ix_watch_events_media_item_id_watched_at",
    "ix_episode_watches_media_item_id_watched_at",
    "ix_episodes_title_id_air_date",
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
    assert_eq!(schema.lines(broken).await, ["11"]);
    database.migrate(History::OURS).await.expect("all of them");
    assert_eq!(schema.lines(broken).await, ["0"]);
    let there = format!(
        "SELECT count(*)::text FROM pg_indexes WHERE schemaname = current_schema()
            AND tablename <> 'titles' AND indexname IN ('{}')",
        BEFOREHAND.join("', '")
    );
    assert_eq!(schema.lines(&there).await, ["11"]);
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

/// They were begun without the password.
#[tokio::test]
async fn a_move_to_another_address_that_was_waiting_is_called_off() {
    let (schema, database) = made_at_baseline().await;
    schema.run(USED).await;
    let waiting = "UPDATE users SET pending_email = 'new@example.com' WHERE id = 1;
        INSERT INTO email_confirmation_codes (user_id, code_hash, purpose, attempts, created_at, expires_at)
        SELECT 1, 'x', purpose, 0, now(), now() + interval '15 minutes'
        FROM unnest(ARRAY['register', 'change_authorize', 'change_confirm']) AS purpose;";
    schema.run(waiting).await;
    database.migrate(History::OURS).await.expect("all of them");
    let pending = "SELECT count(pending_email)::text FROM users";
    assert_eq!(schema.lines(pending).await, ["0"]);
    let good = "SELECT purpose FROM email_confirmation_codes WHERE consumed_at IS NULL";
    assert_eq!(schema.lines(good).await, ["register"]);
    done((schema, database)).await;
}
