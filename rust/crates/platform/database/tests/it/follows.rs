/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/28 00:59:45.160743
+ Revised: 	2026/12/28 15:01:07.846516
*/

//! How many follow each account and how many it follows.

use renar_test_database::TestSchema;

use crate::{done, made, until_one_waits_for};

/// Account 4 is suspended.
pub const PEOPLE: &str =
    "INSERT INTO users (id, username, username_key, email, password_hash, created_at, banned)
    SELECT n, 'user' || n, 'user' || n, n || '@example.com', 'x', now(), n = 4
    FROM generate_series(1, 8) n;";
/// Whose stored numbers aren't what counting says, as profiles did it before.
const WRONG: &str = "SELECT id::text FROM users LEFT JOIN follow_counts ON user_id = id
    WHERE (coalesce(followers, 0), coalesce(following, 0)) <> (
        (SELECT count(*) FROM follows JOIN users AS u ON u.id = follower_id
            WHERE followed_id = users.id AND NOT u.banned),
        (SELECT count(*) FROM follows JOIN users AS u ON u.id = followed_id
            WHERE follower_id = users.id AND NOT u.banned))
    ORDER BY id";

pub async fn assert_counted(schema: &TestSchema, when: &str) {
    assert!(schema.lines(WRONG).await.is_empty(), "{when}");
}

#[tokio::test]
async fn the_numbers_are_right_after_every_change() {
    let (schema, database) = made().await;
    schema.run(PEOPLE).await;
    for change in [
        "INSERT INTO follows (follower_id, followed_id, created_at)
            SELECT a, b, now() FROM generate_series(1, 6) a, generate_series(1, 6) b WHERE a <> b",
        "DELETE FROM follows WHERE follower_id = 1 AND followed_id IN (2, 4)",
        "UPDATE users SET banned = true WHERE id IN (2, 3)",
        "INSERT INTO follows (follower_id, followed_id, created_at) VALUES (2, 7, now()), (7, 2, now())",
        "DELETE FROM follows WHERE followed_id = 3",
        "UPDATE users SET banned = false WHERE id IN (2, 3, 4)",
        "UPDATE users SET banned = false, home_hero_enabled = NOT home_hero_enabled",
    ] {
        schema.run(change).await;
        assert_counted(&schema, change).await;
    }
    let mut work = database.begin().await.expect("a transaction");
    work.remove_account(5).await.expect("it goes");
    work.commit().await.expect("it is kept");
    assert_counted(&schema, "an account is gone").await;
    done((schema, database)).await;
}

/// One transaction follows while another suspends: whichever is first, both are counted.
#[tokio::test]
async fn a_follow_and_a_suspension_at_once_are_both_counted() {
    let (schema, database) = made().await;
    schema.run(PEOPLE).await;
    let follow = "INSERT INTO follows (follower_id, followed_id, created_at) VALUES (1, 2, now())";
    let suspend = "UPDATE users SET banned = NOT banned WHERE id = 1";
    for (first, second) in [(follow, suspend), (suspend, follow)] {
        schema.run("DELETE FROM follows").await;
        let mut one = schema.stay(&format!("BEGIN; {first}")).await;
        let mut other = schema.stay("SELECT 1").await;
        let end = async {
            until_one_waits_for(&schema, "users").await;
            one.tries("COMMIT").await
        };
        assert_eq!(tokio::join!(other.tries(second), end), (true, true));
        assert_counted(&schema, first).await;
    }
    done((schema, database)).await;
}

#[tokio::test]
async fn many_who_follow_and_stop_at_once_dont_block_each_other() {
    let (schema, database) = made().await;
    schema.run(PEOPLE).await;
    let circle = async |by: i32| {
        let mut session = schema.stay("SELECT 1").await;
        for turn in 0..30 {
            let of = (by + turn) % 8 + 1;
            let change = format!(
                "INSERT INTO follows (follower_id, followed_id, created_at)
                    SELECT {by}, {of}, now() WHERE {by} <> {of} ON CONFLICT DO NOTHING;
                DELETE FROM follows WHERE follower_id = {of} AND followed_id = {by};"
            );
            assert!(session.tries(&change).await, "{by} and {of}");
        }
    };
    tokio::join!(circle(1), circle(2), circle(3), circle(5), circle(6));
    assert_counted(&schema, "at the end").await;
    done((schema, database)).await;
}
