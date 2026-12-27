/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/27 16:51:20.346341
+ Revised: 	2026/12/27 18:04:54.260580
*/

//! How many people have a title, which each new entry notes.

use renar_test_database::TestSchema;

use crate::library::new;
use crate::{done, made};

const TITLES: &str =
    "INSERT INTO users (id, username, username_key, email, password_hash, created_at)
    SELECT n, 'u' || n, 'u' || n, 'u' || n || '@example.com', 'x', now()
    FROM generate_series(1, 9) AS n;
    INSERT INTO titles (id, media_type, title, created_at, updated_at)
    SELECT n, 'film', 'T' || n, now(), now() FROM generate_series(1, 3) AS n;";
/// The titles whose count isn't what the entries say.
const WRONG: &str = "SELECT id::text FROM titles WHERE (SELECT count(*) FROM media_items
        WHERE title_id = titles.id)
    <> coalesce((SELECT trackers FROM title_trackers WHERE title_id = titles.id), 0)";

async fn assert_counted(schema: &TestSchema, when: &str) {
    assert!(schema.lines(WRONG).await.is_empty(), "{when}");
}

#[tokio::test]
async fn it_follows_entries_as_they_come_move_and_go() {
    let (schema, database) = made().await;
    schema.run(TITLES).await;
    for change in [
        "INSERT INTO media_items (id, user_id, title_id, status, episodes_watched, is_favorite,
            created_at, updated_at)
        SELECT u * 10 + t, u, t, 'watching', 0, false, now(), now()
        FROM generate_series(1, 9) AS u, generate_series(1, 2) AS t",
        "UPDATE media_items SET title_id = 3 WHERE title_id = 1 AND user_id < 5",
        "UPDATE media_items SET status = 'completed'",
        "DELETE FROM media_items WHERE user_id IN (3, 7)",
        "UPDATE media_items SET title_id = CASE title_id WHEN 1 THEN 3 ELSE 1 END WHERE user_id = 8",
        "DELETE FROM media_items",
    ] {
        schema.run(change).await;
        assert_counted(&schema, change).await;
    }
    done((schema, database)).await;
}

/// The title is held while its entry is made, so each of them counts all those before.
#[tokio::test]
async fn people_who_add_a_title_at_once_each_have_a_number_of_their_own() {
    let (schema, database) = made().await;
    schema.run(TITLES).await;
    let add = |user: i32| {
        let database = database.clone();
        tokio::spawn(async move {
            let mut work = database.begin().await.expect("a transaction");
            work.lock_title(1).await.expect("it is held");
            work.add_entry(&new(user, 1)).await.expect("an entry");
            work.commit().await.expect("it is kept");
        })
    };
    for added in (1..=8).map(add).collect::<Vec<_>>() {
        added.await.expect("it is added");
    }
    let numbers = "SELECT string_agg(renar_trackers_at_add::text, ' '
        ORDER BY renar_trackers_at_add) FROM media_items";
    let all: Vec<String> = (0..8).map(|number| number.to_string()).collect();
    assert_eq!(schema.lines(numbers).await, [all.join(" ")]);
    done((schema, database)).await;
}

/// Two accounts with the same titles go at once: they take the counts in one order.
#[tokio::test]
async fn accounts_deleted_at_once_dont_block_each_other() {
    let (schema, database) = made().await;
    schema.run(TITLES).await;
    schema
        .run(
            "INSERT INTO media_items (user_id, title_id, status, episodes_watched, is_favorite,
                created_at, updated_at)
            SELECT u, t, 'watching', 0, false, now(), now()
            FROM generate_series(1, 8) AS u, generate_series(1, 3) AS t",
        )
        .await;
    let remove = |user: i32| {
        let database = database.clone();
        tokio::spawn(async move {
            let mut work = database.begin().await.expect("a transaction");
            work.remove_account(user).await.expect("it goes");
            work.commit().await.expect("it is kept");
        })
    };
    for removed in (1..=8).map(remove).collect::<Vec<_>>() {
        removed.await.expect("it is removed");
    }
    assert_counted(&schema, "with nobody left").await;
    done((schema, database)).await;
}
