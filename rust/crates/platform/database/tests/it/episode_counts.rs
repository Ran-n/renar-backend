/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/29 12:33:04.775248
+ Revised: 	2026/12/29 15:35:00.286972
*/

//! What the database keeps by itself for the badges: how many episodes each show has, and whose
//! history has to be looked at after an import.

use renar_test_database::TestSchema;

use crate::{done, made};

const SHOWS: &str = "INSERT INTO users (id, username, username_key, email, password_hash, created_at)
        VALUES (1, 'ana', 'ana', 'ana@example.com', 'x', now()),
            (2, 'bea', 'bea', 'bea@example.com', 'x', now());
    INSERT INTO titles (id, media_type, title, created_at, updated_at)
        VALUES (1, 'tv_show', 'One', now(), now()), (2, 'tv_show', 'Two', now(), now());
    INSERT INTO media_items (id, user_id, title_id, status, episodes_watched, is_favorite, created_at,
        updated_at)
        VALUES (1, 1, 1, 'watching', 0, false, now(), now()),
            (2, 2, 1, 'watching', 0, false, now(), now());
    INSERT INTO episodes (title_id, season, episode_number, updated_at)
        SELECT 1, season, n, now() FROM generate_series(0, 2) AS season, generate_series(1, 3) AS n;";
const COUNTS: &str = "SELECT concat_ws(' ', title_id, regular, changes) FROM title_episode_counts
    ORDER BY title_id";
const DUES: &str = "SELECT concat_ws(' ', user_id, coalesce(first_event::text, '-'), is_quiet)
    FROM badge_dues ORDER BY user_id";

async fn has(schema: &TestSchema, query: &str, expected: &[&str]) {
    assert_eq!(schema.lines(query).await, expected);
}

#[tokio::test]
async fn the_regular_episodes_of_a_show_are_counted() {
    let (schema, database) = made().await;
    schema.run(SHOWS).await;
    has(&schema, COUNTS, &["1 6 1"]).await;
    for (change, counts) in [
        // Neither a special nor a length says anything new.
        (
            "INSERT INTO episodes (title_id, season, episode_number, updated_at) VALUES (1, 0, 9, now())",
            "1 6 1",
        ),
        ("UPDATE episodes SET runtime_minutes = 40", "1 6 1"),
        (
            "UPDATE episodes SET air_date = '2026-01-01' WHERE season = 2 AND episode_number = 3",
            "1 6 2",
        ),
        (
            "UPDATE episodes SET season = 0, episode_number = 30 WHERE season = 2 AND episode_number = 3",
            "1 5 3",
        ),
        ("DELETE FROM episodes WHERE season = 2", "1 3 4"),
    ] {
        schema.run(change).await;
        assert_eq!(schema.lines(COUNTS).await, [counts], "{change}");
    }
    let mut work = database.begin().await.expect("a transaction");
    work.merge_titles(1, 2).await.expect("they are joined");
    work.commit().await.expect("it is kept");
    has(&schema, COUNTS, &["2 3 1"]).await;
    schema
        .run("DELETE FROM media_items; DELETE FROM episodes; DELETE FROM title_redirects")
        .await;
    schema.run("DELETE FROM titles").await;
    has(&schema, COUNTS, &[]).await;
    done((schema, database)).await;
}

/// It may make a show complete, whenever it was to be shown.
#[tokio::test]
async fn an_episode_that_goes_is_a_change_of_its_title() {
    let (schema, database) = made().await;
    schema.run(SHOWS).await;
    let changed = "SELECT title_id::text FROM title_fact_changes";
    schema.run("DELETE FROM episodes WHERE season = 0").await;
    has(&schema, changed, &[]).await;
    schema
        .run("DELETE FROM episodes WHERE season = 2 AND episode_number = 3")
        .await;
    has(&schema, changed, &["1"]).await;
    done((schema, database)).await;
}

/// The episodes of a show come after the watches that somebody brought of it.
#[tokio::test]
async fn whoever_brought_watches_is_due_once_their_episodes_have_a_day() {
    let (schema, database) = made().await;
    schema.run(SHOWS).await;
    let watches =
        "INSERT INTO episode_watches (media_item_id, season, episode, watched_at, date_origin)
        VALUES (1, 1, 1, '2020-01-05 20:00Z', 'imported'), (2, 1, 1, '2020-01-05 20:00Z', 'marked');
        DELETE FROM badge_dues";
    schema.run(watches).await;
    let day = |day: &str| {
        format!("UPDATE episodes SET air_date = '{day}' WHERE season = 1 AND episode_number = 1")
    };
    for (change, found) in [
        ("SELECT 1", (0, vec![])),
        (&day("2020-03-01"), (1, vec![])),
        (&day("2020-01-05"), (1, vec![1])),
        ("SELECT 1", (0, vec![])),
    ] {
        schema.run(change).await;
        let looked = database.look_at_changed_titles(500).await;
        assert_eq!(looked, Ok(found.clone()), "{change}");
        let expected: &[&str] = if found.1.is_empty() { &[] } else { &["1 - t"] };
        assert_eq!(schema.lines(DUES).await, expected, "{change}");
        schema.run("DELETE FROM badge_dues").await;
    }
    done((schema, database)).await;
}

#[tokio::test]
async fn an_import_makes_its_account_due_and_says_so() {
    let (schema, database) = made().await;
    schema.run(SHOWS).await;
    let watch = |episode: i32, origin: &str, file: &str| {
        format!(
            "INSERT INTO episode_watches (media_item_id, season, episode, watched_at, date_origin, from_export)
            VALUES (1, 1, {episode}, now(), {origin}, {file})"
        )
    };
    for (origin, file, due) in [
        ("'marked'", "NULL", false),
        ("'bulk'", "NULL", false),
        ("'edited'", "NULL", false),
        ("'assumed'", "NULL", false),
        ("'imported'", "true", false),
        ("NULL", "true", false),
        ("'imported'", "NULL", true),
        ("NULL", "NULL", true),
    ] {
        schema.run(&watch(1, origin, file)).await;
        let expected: &[&str] = if due { &["1 - t"] } else { &[] };
        assert_eq!(schema.lines(DUES).await, expected, "{origin} {file}");
        schema
            .run("DELETE FROM episode_watches; DELETE FROM badge_dues")
            .await;
    }
    // One that is dated otherwise, and one that goes; a grade changes nothing.
    schema.run(&watch(1, "'imported'", "NULL")).await;
    for (change, due) in [
        ("UPDATE episode_watches SET rating = 80", false),
        ("UPDATE episode_watches SET date_origin = 'edited'", true),
        ("UPDATE episode_watches SET date_origin = 'imported'", true),
        ("DELETE FROM episode_watches", true),
    ] {
        schema.run("DELETE FROM badge_dues").await;
        schema.run(change).await;
        assert_eq!(!schema.lines(DUES).await.is_empty(), due, "{change}");
    }
    done((schema, database)).await;
}
