/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/28 00:59:58.196557
+ Revised: 	2026/12/28 00:59:58.196557
*/

//! How long things take with very much to do. Not a part of the checks:
//! `cargo test -p renar-platform-database --test it large -- --ignored --nocapture --test-threads 1`

use std::time::{Duration, Instant};

use renar_platform_database::{Database, History};
use renar_test_database::TestSchema;

use crate::joining::assert_counted;
use crate::{done, made, made_at_baseline};

/// 50,000 people and two titles.
const OWNERS: &str =
    "INSERT INTO users (id, username, username_key, email, password_hash, created_at)
    SELECT n, 'u' || n, 'u' || n, 'u' || n || '@example.com', 'x', now()
    FROM generate_series(1, 50000) AS n;
    INSERT INTO titles (id, media_type, title, runtime_minutes, created_at, updated_at)
        VALUES (1, 'tv_show', 'Larkhollow', 30, now(), now()), (2, 'tv_show', 'Larkhollow', 40, now(), now());";
/// One account and 20,000 titles.
const LIBRARY: &str =
    "INSERT INTO users (id, username, username_key, email, password_hash, created_at)
        VALUES (1, 'ana', 'ana', 'ana@example.com', 'x', now());
    INSERT INTO titles (id, media_type, title, runtime_minutes, created_at, updated_at)
        SELECT n, 'tv_show', 'T' || n, 30, now(), now() FROM generate_series(1, 20000) n;";
/// How many entries, and whose and of what each is, by its number `n`.
const ANAS: (usize, &str) = (20_000, "1, n");

/// Adds entries, each graded and with so many graded episodes. A few at a time: one transaction for
/// all would write one account thousands of times.
async fn fill(schema: &TestSchema, (entries, of): (usize, &str), episodes: i32) {
    let mut session = schema.stay("SELECT 1").await;
    for first in (1..=entries).step_by(500) {
        let last = first + 499;
        let add = format!(
            "INSERT INTO media_items (id, user_id, title_id, status, episodes_watched, is_favorite,
                rating, created_at, updated_at)
            SELECT n, {of}, 'watching', {episodes}, false, 80, now(), now()
            FROM generate_series({first}, {last}) AS n;
            INSERT INTO episode_watches (media_item_id, season, episode, rating, watched_at)
            SELECT entry, 1, n, 70, now()
            FROM generate_series({first}, {last}) AS entry, generate_series(1, {episodes}) AS n;"
        );
        session.run(&add).await;
    }
    session.run("ANALYZE").await;
}

/// Joins title 1 to title 2. How many steps it took, the longest of them, and the last transaction.
async fn join(database: &Database) -> (usize, Duration, Duration) {
    let (mut count, mut longest) = (0, Duration::ZERO);
    let mut step = Instant::now();
    while database.join_step(1, 2).await.expect("it runs").is_some() {
        count += 1;
        longest = longest.max(step.elapsed());
        step = Instant::now();
    }
    let mut work = database.begin_giving_way().await.expect("a transaction");
    work.merge_titles(1, 2).await.expect("they are joined");
    work.commit().await.expect("it is kept");
    (count, longest, step.elapsed())
}

async fn measure_joining(entries: usize) {
    let (schema, database) = made().await;
    schema.run(OWNERS).await;
    let of = "(n - 1) % 50000 + 1, (n - 1) / 50000 + 1";
    fill(&schema, (entries, of), 10).await;
    let start = Instant::now();
    let told = join(&database).await;
    let all = start.elapsed();
    println!("steps, the longest, the last: {told:?}, all {all:?}");
    assert_counted(&schema, "at the end").await;
    done((schema, database)).await;
}

#[tokio::test]
#[ignore = "it measures"]
async fn joining_titles_that_fifty_thousand_have_both_of() {
    measure_joining(100_000).await;
}

#[tokio::test]
#[ignore = "it measures"]
async fn joining_a_title_of_fifty_thousand_to_one_nobody_has() {
    measure_joining(50_000).await;
}

#[tokio::test]
#[ignore = "it measures"]
async fn deleting_a_very_large_library() {
    let (schema, database) = made().await;
    schema.run(LIBRARY).await;
    fill(&schema, ANAS, 10).await;
    let start = Instant::now();
    let mut work = database.begin_giving_way().await.expect("a transaction");
    work.remove_account(1).await.expect("it goes");
    work.commit().await.expect("it is kept");
    println!("an account with 200,000 watches: {:?}", start.elapsed());
    assert_counted(&schema, "at the end").await;
    done((schema, database)).await;
}

/// What every request pays for the triggers.
#[tokio::test]
#[ignore = "it measures"]
async fn marking_one_episode() {
    let (schema, database) = made().await;
    schema.run(LIBRARY).await;
    fill(&schema, ANAS, 10).await;
    let mut session = schema.stay("SELECT 1").await;
    let start = Instant::now();
    for entry in 1..=1000 {
        let mark = format!(
            "INSERT INTO episode_watches (media_item_id, season, episode, watched_at)
                VALUES ({entry}, 1, 11, now());
            UPDATE media_items SET episodes_watched = 11 WHERE id = {entry};"
        );
        session.run(&mark).await;
    }
    println!("a mark: {:?}", start.elapsed() / 1000);
    let start = Instant::now();
    for entry in 1..=1000 {
        let unmark = format!(
            "DELETE FROM episode_watches WHERE media_item_id = {entry} AND episode = 11;
            UPDATE media_items SET episodes_watched = 10 WHERE id = {entry};"
        );
        session.run(&unmark).await;
    }
    println!("an unmark: {:?}", start.elapsed() / 1000);
    drop(session);
    done((schema, database)).await;
}

/// An older database with two million watched episodes and as many times watched.
#[tokio::test]
#[ignore = "it measures"]
async fn updating_a_database_of_two_million_watches() {
    let (schema, database) = made_at_baseline().await;
    schema.run(LIBRARY).await;
    fill(&schema, ANAS, 100).await;
    let events = "INSERT INTO watch_events (media_item_id, season, episode, watched_at)
        SELECT media_item_id, season, episode, watched_at FROM episode_watches";
    schema.run(events).await;
    let start = Instant::now();
    database.migrate(History::OURS).await.expect("all of them");
    println!("the update: {:?}", start.elapsed());
    done((schema, database)).await;
}
