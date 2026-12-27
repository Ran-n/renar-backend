/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/27 16:51:20.312343
+ Revised: 	2026/12/27 18:04:53.887628
*/

//! What a change of a title means for everyone who has it, when they are more than fit in one go.

use renar_platform_database::{Database, Title};
use renar_test_database::TestSchema;

use crate::{done, made};

/// More than two people are too many here.
const FEW: &str =
    "CREATE OR REPLACE FUNCTION _shared_at_once() RETURNS integer LANGUAGE sql IMMUTABLE
    AS $$ SELECT 2; $$;";
/// Five people with a series of three episodes, one of which is longer than the others. Each watched
/// as many as their number, up to three; the last says they finished it and marked none.
const WATCHING: &str = "INSERT INTO users (id, username, username_key, email, password_hash, created_at)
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

async fn hand_out_all(database: &Database) {
    while database.hand_out_minutes().await.expect("it runs") > 0 {}
}

async fn assert_right(schema: &TestSchema, when: &str) {
    assert!(schema.lines(WRONG).await.is_empty(), "{when}");
}

#[tokio::test]
async fn a_few_people_have_their_minutes_at_once() {
    let (schema, database) = made().await;
    schema.run(WATCHING).await;
    schema.run("UPDATE titles SET runtime_minutes = 45").await;
    assert_eq!(schema.lines(OWED).await, ["0"]);
    // The second episode counts its own 55.
    assert_eq!(schema.lines(TOTALS).await, ["45 100 145 145 135"]);
    done((schema, database)).await;
}

#[tokio::test]
async fn many_people_are_owed_theirs_until_they_are_handed_out() {
    let (schema, database) = made().await;
    schema.run(&format!("{FEW}{WATCHING}")).await;
    let before = schema.lines(TOTALS).await;
    schema.run("UPDATE titles SET runtime_minutes = 45").await;
    assert_eq!(schema.lines(TOTALS).await, before, "nobody is held up");
    hand_out_all(&database).await;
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

/// Makes every change, and looks at the totals after each. `few` is empty or [`FEW`].
async fn assert_right_throughout(few: &str) {
    let (schema, database) = made().await;
    schema.run(&format!("{few}{WATCHING}")).await;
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

#[tokio::test]
async fn a_total_is_right_after_every_change_for_a_few() {
    assert_right_throughout("").await;
}

#[tokio::test]
async fn a_total_and_what_is_owed_are_right_together_after_every_change_for_many() {
    assert_right_throughout(FEW).await;
}

/// Two servers and somebody who goes on watching meanwhile.
#[tokio::test]
async fn nothing_is_handed_out_twice_or_lost_while_people_watch() {
    let (schema, database) = made().await;
    schema.run(&format!("{FEW}{WATCHING}")).await;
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
    hand_out_all(&database).await;
    assert_eq!(schema.lines(OWED).await, ["0"]);
    done((schema, database)).await;
}

#[tokio::test]
async fn what_a_deleted_account_was_owed_goes_to_nobody() {
    let (schema, database) = made().await;
    schema.run(&format!("{FEW}{WATCHING}")).await;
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

async fn settle(database: &Database) -> Title {
    let mut work = database.begin().await.expect("a transaction");
    let title = work.title(1).await.expect("a look").expect("it");
    work.settle_entries(&title).await.expect("they are settled");
    work.commit().await.expect("it is kept");
    title
}

#[tokio::test]
async fn a_show_that_ends_is_finished_for_a_thousand_at_once_and_then_the_rest() {
    let (schema, database) = made().await;
    schema.run(MANY).await;
    settle(&database).await;
    assert_eq!(schema.lines(FINISHED).await, ["1000"]);
    let mut steps = 0;
    while database.settle_more().await.expect("it runs") {
        steps += 1;
    }
    assert_eq!(
        (steps, schema.lines(FINISHED).await),
        (2, vec!["2500".to_owned()])
    );
    done((schema, database)).await;
}

#[tokio::test]
async fn one_who_changed_meanwhile_keeps_what_they_have() {
    let (schema, database) = made().await;
    schema.run(MANY).await;
    settle(&database).await;
    let dropped = "UPDATE media_items SET status = 'dropped' WHERE id = 2000";
    schema.run(dropped).await;
    while database.settle_more().await.expect("it runs") {}
    let kept = "SELECT status::text FROM media_items WHERE id = 2000";
    assert_eq!(schema.lines(kept).await, ["dropped"]);
    done((schema, database)).await;
}

/// Its entries go to the other title, those not looked at yet among them.
#[tokio::test]
async fn a_title_that_is_joined_meanwhile_is_still_settled() {
    let (schema, database) = made().await;
    schema.run(MANY).await;
    settle(&database).await;
    schema
        .run(
            "INSERT INTO titles (id, media_type, title, tmdb_id, total_episodes, show_status, created_at,
                updated_at) VALUES (2, 'tv_show', 'Larkhollow', 5, 1, 'Ended', now(), now())",
        )
        .await;
    let mut work = database.begin().await.expect("a transaction");
    work.merge_titles(1, 2).await.expect("they are joined");
    work.commit().await.expect("it is kept");
    while database.settle_more().await.expect("it runs") {}
    assert_eq!(schema.lines(FINISHED).await, ["2500"]);
    done((schema, database)).await;
}
