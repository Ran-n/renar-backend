/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/27 16:51:20.312343
+ Revised: 	2026/12/28 05:07:05.549684
*/

//! What a change of a title means for everyone who has it: never done by whoever changes it.

use renar_platform_database::Database;
use renar_test_database::TestSchema;

use crate::{done, made};

/// Five people with a series of three episodes, one of which is longer than the others. Each watched
/// as many as their number, up to three; the last says they finished it and marked none.
pub const WATCHING: &str = "INSERT INTO users (id, username, username_key, email, password_hash, created_at)
    SELECT n, 'u' || n, 'u' || n, 'u' || n || '@example.com', 'x', now()
    FROM generate_series(1, 5) AS n;
    INSERT INTO titles (id, media_type, title, runtime_minutes, total_episodes, created_at, updated_at)
        VALUES (1, 'tv_show', 'Larkhollow', 30, 3, now(), now());
    INSERT INTO episodes (title_id, season, episode_number, runtime_minutes, updated_at)
        VALUES (1, 1, 1, NULL, now()), (1, 1, 2, 55, now()), (1, 1, 3, NULL, now());
    INSERT INTO media_items (id, user_id, title_id, status, episodes_watched, is_favorite, created_at,
        updated_at)
    SELECT n, n, 1, CASE WHEN n = 5 THEN 'completed' ELSE 'watching' END::watchstatus,
        CASE WHEN n = 5 THEN 0 ELSE least(n, 3) END, false, now(), now()
    FROM generate_series(1, 5) AS n;
    INSERT INTO episode_watches (media_item_id, season, episode, watched_at)
    SELECT entry, 1, episode, now() FROM generate_series(1, 4) AS entry,
        generate_series(1, 3) AS episode WHERE episode <= entry;";
/// Whose total, with what they are owed, isn't what their library adds up to.
const WRONG: &str = "SELECT u.id::text FROM users u WHERE u.total_watch_minutes
        + (SELECT coalesce(sum(minutes), 0) FROM owed_watch_minutes WHERE user_id = u.id)
        <> (SELECT coalesce(sum(_watch_minutes_contribution(m.status::text, m.episodes_watched,
                t.media_type::text, t.runtime_minutes, t.total_episodes)
                + _item_corrections(m.id, m.title_id)), 0)
            FROM media_items m JOIN titles t ON t.id = m.title_id WHERE m.user_id = u.id)
    ORDER BY u.id";
const OWED: &str = "SELECT count(*)::text FROM owed_watch_minutes";
const TOTALS: &str = "SELECT string_agg(total_watch_minutes::text, ' ' ORDER BY id) FROM users";

/// Whatever is owed. Somebody who watches may be in the way: it is tried again then.
pub async fn hand_out_all(database: &Database) {
    loop {
        match database.hand_out_minutes().await {
            Ok(0) => return,
            Ok(_) => {}
            Err(failure) => assert!(failure.gave_way(), "{failure}"),
        }
    }
}

/// Counts anew whoever marked something while a length changed, once they are all done. It would wait
/// for the transactions of every other test too: as if those were done.
pub async fn recount(schema: &TestSchema, database: &Database) {
    assert_eq!(
        schema.lines("SELECT count(*)::text FROM new_lengths").await,
        ["1"]
    );
    if !database.find_racers().await.expect("it runs") {
        schema.run("UPDATE new_lengths SET until = '3'").await;
        assert_eq!(database.find_racers().await, Ok(true));
    }
    while let Some(user) = database.next_to_recount(0).await.expect("it runs") {
        database.recount_noted(user).await.expect("it runs");
    }
}

pub async fn assert_right(schema: &TestSchema, when: &str) {
    assert!(schema.lines(WRONG).await.is_empty(), "{when}");
}

#[tokio::test]
async fn people_are_owed_their_minutes_until_they_are_handed_out() {
    let (schema, database) = made().await;
    schema.run(WATCHING).await;
    let before = schema.lines(TOTALS).await;
    schema.run("UPDATE titles SET runtime_minutes = 45").await;
    assert_eq!(schema.lines(TOTALS).await, before, "nobody is held up");
    hand_out_all(&database).await;
    // The second episode counts its own 55.
    assert_eq!(schema.lines(TOTALS).await, ["45 100 145 145 135"]);
    assert_eq!(schema.lines(OWED).await, ["0"]);
    done((schema, database)).await;
}

/// Each of these changes what a title is worth to many, or what one person has of it.
const CHANGES: [&str; 11] = [
    "UPDATE titles SET runtime_minutes = 45",
    "UPDATE titles SET total_episodes = 7",
    "UPDATE episodes SET runtime_minutes = 20 WHERE episode_number < 3",
    "UPDATE episodes SET season = 2 WHERE episode_number = 2",
    "INSERT INTO episode_watches (media_item_id, season, episode, watched_at) VALUES (1, 1, 3, now());
        UPDATE media_items SET episodes_watched = 2 WHERE id = 1",
    "UPDATE titles SET runtime_minutes = NULL",
    "DELETE FROM episodes WHERE episode_number = 1",
    "INSERT INTO episodes (title_id, season, episode_number, runtime_minutes, updated_at)
        VALUES (1, 1, 1, 61, now()), (1, 1, 2, 62, now())",
    "DELETE FROM episode_watches WHERE media_item_id = 3; DELETE FROM media_items WHERE id = 3",
    "UPDATE episodes SET season = 1 WHERE season = 2 AND NOT EXISTS (
        SELECT FROM episodes WHERE season = 1 AND episode_number = 2)",
    "UPDATE titles SET runtime_minutes = 33, total_episodes = 9",
];

#[tokio::test]
async fn a_total_and_what_is_owed_are_right_together_after_every_change() {
    let (schema, database) = made().await;
    schema.run(WATCHING).await;
    for change in CHANGES {
        schema.run(change).await;
        assert_right(&schema, change).await;
        database.hand_out_minutes().await.expect("it runs");
        assert_right(&schema, change).await;
    }
    hand_out_all(&database).await;
    assert_right(&schema, "at the end").await;
    assert_eq!(schema.lines(OWED).await, ["0"]);
    done((schema, database)).await;
}

/// Two servers and somebody who goes on watching meanwhile.
#[tokio::test]
async fn nothing_is_handed_out_twice_or_lost_while_people_watch() {
    let (schema, database) = made().await;
    schema.run(WATCHING).await;
    let watch = async {
        for episode in 10..30 {
            let mark = format!(
                "INSERT INTO episode_watches (media_item_id, season, episode, watched_at)
                    VALUES (4, 1, {episode}, now());
                UPDATE media_items SET episodes_watched = episodes_watched + 1 WHERE id = 4;"
            );
            schema.run(&mark).await;
        }
    };
    let change = async {
        for minutes in 31..51 {
            let change = format!("UPDATE titles SET runtime_minutes = {minutes}");
            schema.run(&change).await;
            hand_out_all(&database).await;
        }
    };
    let other = async {
        for _ in 0..20 {
            hand_out_all(&database).await;
        }
    };
    tokio::join!(watch, change, other);
    recount(&schema, &database).await;
    hand_out_all(&database).await;
    assert_right(&schema, "at the end").await;
    assert_eq!(schema.lines(OWED).await, ["0"]);
    done((schema, database)).await;
}

#[tokio::test]
async fn what_a_deleted_account_was_owed_goes_to_nobody() {
    let (schema, database) = made().await;
    schema.run(WATCHING).await;
    schema.run("UPDATE titles SET runtime_minutes = 45").await;
    let mut work = database.begin().await.expect("a transaction");
    work.remove_account(2).await.expect("it goes");
    work.commit().await.expect("it is kept");
    hand_out_all(&database).await;
    assert_eq!(schema.lines(TOTALS).await, ["45 145 145 135"]);
    done((schema, database)).await;
}

/// 2,500 people who watched every episode there is of a series that goes on.
const MANY: &str = "INSERT INTO users (id, username, username_key, email, password_hash, created_at)
    SELECT n, 'u' || n, 'u' || n, 'u' || n || '@example.com', 'x', now()
    FROM generate_series(1, 2500) AS n;
    INSERT INTO titles (id, media_type, title, total_episodes, show_status, created_at, updated_at)
        VALUES (1, 'tv_show', 'Larkhollow', 1, 'Ended', now(), now());
    INSERT INTO media_items (id, user_id, title_id, status, episodes_watched, is_favorite, created_at,
        updated_at)
    SELECT n, n, 1, 'watching', 1, false, now(), now() FROM generate_series(1, 2500) AS n;";
const FINISHED: &str = "SELECT count(*)::text FROM media_items WHERE status = 'completed'";

async fn note(database: &Database) {
    let mut work = database.begin().await.expect("a transaction");
    work.settle_entries(1).await.expect("it is noted");
    work.commit().await.expect("it is kept");
}

async fn settle_all(database: &Database) {
    while let Some(title) = database.next_unsettled(0).await.expect("a look") {
        while database.settle_step(title).await.expect("it runs") {}
    }
}

#[tokio::test]
async fn a_show_that_ends_is_finished_for_a_thousand_at_a_time() {
    let (schema, database) = made().await;
    schema.run(MANY).await;
    note(&database).await;
    let mut finished = schema.lines(FINISHED).await;
    for _ in 0..3 {
        database.settle_step(1).await.expect("it runs");
        finished.extend(schema.lines(FINISHED).await);
    }
    assert_eq!(finished, ["0", "1000", "2000", "2500"]);
    assert_eq!(database.next_unsettled(0).await, Ok(None));
    done((schema, database)).await;
}

/// Somebody is at an entry of one title: the others are found all the same.
#[tokio::test]
async fn a_title_that_waits_keeps_no_other_waiting() {
    let (schema, database) = made().await;
    schema.run(MANY).await;
    let more = "INSERT INTO titles (id, media_type, title, created_at, updated_at)
            VALUES (2, 'tv_show', 'Saltmarsh', now(), now());
        INSERT INTO unsettled_titles (title_id, after_entry) VALUES (1, 0), (2, 0);";
    schema.run(more).await;
    let owner = "BEGIN; SELECT FROM media_items WHERE id = 1 FOR UPDATE";
    let owner = schema.stay(owner).await;
    let failure = database.settle_step(1).await.expect_err("it is held");
    assert!(failure.gave_way(), "{failure}");
    assert_eq!(database.next_unsettled(1).await, Ok(Some(2)));
    assert_eq!(database.settle_step(2).await, Ok(false));
    drop(owner);
    done((schema, database)).await;
}

#[tokio::test]
async fn one_who_changed_meanwhile_keeps_what_they_have() {
    let (schema, database) = made().await;
    schema.run(MANY).await;
    note(&database).await;
    database.settle_step(1).await.expect("it runs");
    let dropped = "UPDATE media_items SET status = 'dropped' WHERE id = 2000";
    schema.run(dropped).await;
    settle_all(&database).await;
    let kept = "SELECT status::text FROM media_items WHERE id = 2000";
    assert_eq!(schema.lines(kept).await, ["dropped"]);
    done((schema, database)).await;
}

/// Its entries go to the other title, those not looked at yet among them.
#[tokio::test]
async fn a_title_that_is_joined_meanwhile_is_still_settled() {
    let (schema, database) = made().await;
    schema.run(MANY).await;
    note(&database).await;
    database.settle_step(1).await.expect("it runs");
    schema
        .run(
            "INSERT INTO titles (id, media_type, title, tmdb_id, total_episodes, show_status, created_at,
                updated_at) VALUES (2, 'tv_show', 'Larkhollow', 5, 1, 'Ended', now(), now())",
        )
        .await;
    let mut work = database.begin().await.expect("a transaction");
    work.merge_titles(1, 2).await.expect("they are joined");
    work.commit().await.expect("it is kept");
    settle_all(&database).await;
    assert_eq!(schema.lines(FINISHED).await, ["2500"]);
    done((schema, database)).await;
}
