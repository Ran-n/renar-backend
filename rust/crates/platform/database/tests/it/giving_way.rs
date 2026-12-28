/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/28 00:59:47.388036
+ Revised: 	2026/12/28 04:41:28.967690
*/

//! Who waits for whom: no two block each other, and what holds much lets requests pass.

use renar_platform_database::{Database, Failure};
use renar_test_database::TestSchema;

use crate::joining::{BOTH, assert_counted};
use crate::shared_out::hand_out_all;
use crate::{done, made, until_one_waits_for};

/// Both graded all of these titles, which each account took in another order.
const GRADED: &str = "INSERT INTO titles (id, media_type, title, created_at, updated_at)
        SELECT n, 'film', 'T' || n, now(), now() FROM generate_series(101, 400) n;
    INSERT INTO media_items (id, user_id, title_id, status, episodes_watched, is_favorite, rating, created_at,
        updated_at)
    SELECT who * 10000 + n, who, CASE who WHEN 1 THEN n ELSE 501 - n END, 'completed', 0, false, 30 + who * 20, now(), now()
    FROM generate_series(1, 2) who, generate_series(101, 400) n;";

async fn ban(schema: &TestSchema, user: i32) -> bool {
    let mut session = schema.stay("SELECT 1").await;
    let turn = format!("UPDATE users SET banned = NOT banned WHERE id = {user}");
    let mut all = true;
    for _ in 0..10 {
        all &= session.tries(&turn).await;
    }
    all
}

#[tokio::test]
async fn two_suspensions_at_once_wait_for_each_other() {
    let (schema, database) = made().await;
    schema.run(&format!("{BOTH}{GRADED}")).await;
    assert_eq!(tokio::join!(ban(&schema, 1), ban(&schema, 2)), (true, true));
    assert_counted(&schema, "both are back").await;
    let one = "UPDATE users SET banned = true WHERE id = 1";
    schema.run(one).await;
    let sums = "SELECT DISTINCT rating_sum || ' ' || rating_count FROM titles WHERE id > 100";
    assert_eq!(schema.lines(sums).await, ["70 1"]);
    done((schema, database)).await;
}

/// People grade a title and mark its episodes while its catalogue changes it, as fast as they can.
#[tokio::test]
async fn whoever_grades_a_title_isnt_refused_while_it_changes() {
    let (schema, database) = made().await;
    schema.run(BOTH).await;
    let a_few = "DELETE FROM episode_watches WHERE media_item_id > 100;
        DELETE FROM media_items WHERE id > 100;";
    schema.run(a_few).await;
    let grade = async |user: i32| {
        let mut session = schema.stay("SELECT 1").await;
        for turn in 1..21 {
            let change = format!(
                "BEGIN; SELECT FROM media_items WHERE id = {user} FOR UPDATE;
                INSERT INTO episode_watches (media_item_id, season, episode, watched_at)
                    VALUES ({user}, 2, {turn}, now());
                UPDATE media_items SET rating = {turn}, episodes_watched = episodes_watched + 1
                    WHERE id = {user}; COMMIT;"
            );
            assert!(session.tries(&change).await, "{user} at {turn}");
        }
    };
    let refresh = async {
        let mut session = schema.stay("SELECT 1").await;
        for minutes in 31..61 {
            let change = format!(
                "BEGIN; UPDATE titles SET runtime_minutes = {minutes} WHERE id = 1;
                UPDATE episodes SET runtime_minutes = {minutes} + 5 WHERE title_id = 1; COMMIT;"
            );
            assert!(session.tries(&change).await, "{minutes}");
        }
    };
    let chores = async {
        for _ in 0..5 {
            hand_out_all(&database).await;
        }
    };
    tokio::join!(grade(1), grade(2), grade(3), refresh, chores);
    crate::shared_out::recount(&schema, &database).await;
    hand_out_all(&database).await;
    assert_counted(&schema, "at the end").await;
    done((schema, database)).await;
}

async fn join(database: &Database) -> Result<(), Failure> {
    let mut work = database.begin_giving_way().await?;
    work.merge_titles(1, 2).await?;
    work.commit().await
}

/// Somebody holds an entry and then wants its title, which whoever joins it holds already.
#[tokio::test]
async fn joining_titles_gives_way_to_a_request() {
    let (schema, database) = made().await;
    schema.run(BOTH).await;
    let request = "BEGIN; SELECT FROM media_items WHERE id = 9 FOR UPDATE";
    let mut request = schema.stay(request).await;
    let end = async {
        until_one_waits_for(&schema, "media_items").await;
        let grade = "UPDATE media_items SET rating = 10 WHERE id = 9; COMMIT";
        request.tries(grade).await
    };
    let (joined, graded) = tokio::join!(join(&database), end);
    assert!(joined.is_err_and(|failure| failure.gave_way()));
    assert!(graded, "the request goes on");
    join(&database).await.expect("they are joined now");
    assert_counted(&schema, "at the end").await;
    done((schema, database)).await;
}

/// Accounts 1 and 2 graded the same 300 episodes of title 1, one from the first on and the other from
/// the last.
const EPISODES: &str = "INSERT INTO users (id, username, username_key, email, password_hash, created_at)
        SELECT n, 'u' || n, 'u' || n, 'u' || n || '@example.com', 'x', now() FROM generate_series(1, 2) n;
    INSERT INTO titles (id, media_type, title, created_at, updated_at)
        SELECT n, 'tv_show', 'T' || n, now(), now() FROM generate_series(1, 2) n;
    INSERT INTO media_items (id, user_id, title_id, status, episodes_watched, is_favorite, created_at, updated_at)
        SELECT n, n, 1, 'watching', 300, false, now(), now() FROM generate_series(1, 2) n;
    INSERT INTO episode_watches (media_item_id, season, episode, rating, watched_at)
        SELECT 1, 1, n, 50, now() FROM generate_series(1, 300) n ORDER BY n;
    INSERT INTO episode_watches (media_item_id, season, episode, rating, watched_at)
        SELECT 2, 1, n, 50, now() FROM generate_series(1, 300) n ORDER BY n DESC;";

/// Each entry goes to the other title and back, with the grades of its episodes.
#[tokio::test]
async fn two_entries_that_move_at_once_wait_for_each_other() {
    let (schema, database) = made().await;
    schema.run(EPISODES).await;
    let go = async |entry: i32| {
        // Read as they were written, as PostgreSQL does with an entry of very many.
        let mut session = schema.stay("SET enable_indexscan = off").await;
        let turn = format!("UPDATE media_items SET title_id = 3 - title_id WHERE id = {entry}");
        for _ in 0..20 {
            assert!(session.tries(&turn).await, "entry {entry}");
        }
    };
    tokio::join!(go(1), go(2));
    assert_counted(&schema, "both are back").await;
    done((schema, database)).await;
}
