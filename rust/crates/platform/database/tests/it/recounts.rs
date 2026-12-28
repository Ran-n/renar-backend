/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/28 01:00:09.528423
+ Revised: 	2026/12/28 04:41:29.398150
*/

//! Watch time that a mark and a new length, written at the same moment, made wrong.

use renar_platform_database::Database;

use crate::shared_out::{WATCHING, assert_right, hand_out_all, recount};
use crate::{done, made};

const TOTAL: &str = "SELECT total_watch_minutes::text FROM users WHERE id = 1";
const MARK: &str = "BEGIN; INSERT INTO episode_watches (media_item_id, season, episode, watched_at)
        VALUES (1, 1, 3, now());
    UPDATE media_items SET episodes_watched = 2 WHERE id = 1;";

/// The mark counts the third episode with 30 minutes and is kept after the change to 45, which didn't
/// see it.
#[tokio::test]
async fn a_mark_made_while_a_length_changes_is_counted_anew() {
    let (schema, database) = made().await;
    schema.run(WATCHING).await;
    let mut marking = schema.stay(MARK).await;
    schema.run("UPDATE titles SET runtime_minutes = 45").await;
    // Whoever marks isn't done yet: nothing can be known.
    assert_eq!(database.find_racers().await, Ok(false));
    marking.run("COMMIT").await;
    hand_out_all(&database).await;
    assert_eq!(schema.lines(TOTAL).await, ["75"], "this is what goes wrong");
    recount(&schema, &database).await;
    assert_eq!(schema.lines(TOTAL).await, ["90"]);
    assert_right(&schema, "it is counted anew").await;
    done((schema, database)).await;
}

/// The same with the length of an episode, and a change that is itself still under way.
#[tokio::test]
async fn an_episode_that_gets_its_length_meanwhile_is_counted_anew() {
    let (schema, database) = made().await;
    schema.run(WATCHING).await;
    let mut changing = schema
        .stay("BEGIN; UPDATE episodes SET runtime_minutes = 70 WHERE episode_number = 3")
        .await;
    schema.run(&format!("{MARK} COMMIT;")).await;
    changing.run("COMMIT").await;
    hand_out_all(&database).await;
    recount(&schema, &database).await;
    assert_eq!(schema.lines(TOTAL).await, ["100"]);
    assert_right(&schema, "it is counted anew").await;
    done((schema, database)).await;
}

async fn round(database: &Database) {
    let mut after = 0;
    while let users = database.accounts_after(after).await.expect("a look")
        && let Some(last) = users.last()
    {
        for user in &users {
            database.recount_account(*user).await.expect("it runs");
        }
        after = *last;
    }
}

#[tokio::test]
async fn a_total_that_went_wrong_is_put_right_less_what_is_still_owed() {
    let (schema, database) = made().await;
    schema.run(WATCHING).await;
    // More accounts than are counted in one go.
    let more = "INSERT INTO users (id, username, username_key, email, password_hash, created_at,
            total_watch_minutes)
        SELECT n, 'u' || n, 'u' || n, 'u' || n || '@example.com', 'x', now(), 9
        FROM generate_series(6, 30) AS n;
        UPDATE titles SET runtime_minutes = 45;
        UPDATE users SET total_watch_minutes = total_watch_minutes + id WHERE id < 6;";
    schema.run(more).await;
    round(&database).await;
    assert_right(&schema, "with what is owed").await;
    hand_out_all(&database).await;
    assert_right(&schema, "without").await;
    let wrong = "SELECT count(*)::text FROM users WHERE id > 5 AND total_watch_minutes <> 0";
    assert_eq!(schema.lines(wrong).await, ["0"]);
    let version = "SELECT string_agg(xmin::text, ' ' ORDER BY id) FROM users";
    let before = schema.lines(version).await;
    round(&database).await;
    assert!(database.any_account().await.is_ok_and(|any| any <= 30));
    // Compared by what is written: a lock leaves its mark in xmax alone.
    assert_eq!(
        schema.lines(version).await,
        before,
        "what is right isn't written"
    );
    done((schema, database)).await;
}
