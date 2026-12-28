/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:38:51.047761
+ Revised: 	2026/12/28 04:41:29.616131
*/

//! What the periodic tasks and the commands ask of the database.

mod forgotten;

use chrono::{TimeDelta, Utc};
use renar_platform_database::upkeep::{Aired, INTERVALS, TASKS, TaskSpec};

use crate::{done, made};

/// Titles nobody saw for 40 days. 1, 2, 3, 4, 6, 7, 9 and 14 are each kept by something else;
/// 10 has only what the catalogue told, 15 totals of grades that nobody gives any more, and 11 was seen
/// yesterday. 12 is the book of 1, and 13 the book of 10.
const TITLES: &str = "INSERT INTO users
        (id, username, username_key, email, password_hash, created_at)
    VALUES (1, 'ana', 'ana', 'ana@example.com', 'x', now()),
        (2, 'bea', 'bea', 'bea@example.com', 'x', now());
    INSERT INTO titles (id, media_type, title, created_at, updated_at, last_seen_at)
    SELECT n, 'film', 'T' || n, now() - interval '90 days', now(),
        CASE WHEN n = 11 THEN now() - interval '1 day' WHEN n % 2 = 0
            THEN now() - interval '40 days' END
    FROM generate_series(1, 15) AS n;
    INSERT INTO media_items
        (id, user_id, title_id, status, episodes_watched, is_favorite, created_at, updated_at)
    VALUES (1, 1, 1, 'dropped', 0, false, now(), now());
    INSERT INTO comments (user_id, title_id, text, created_at) VALUES (1, 2, 'Salt.', now());
    INSERT INTO reviews (user_id, title_id, text, rating, created_at, updated_at)
        VALUES (1, 3, 'Salt.', 50, now(), now());
    INSERT INTO lists (id, user_id, name, created_at, updated_at) VALUES (1, 1, 'L', now(), now());
    INSERT INTO list_items (list_id, title_id, position, created_at) VALUES (1, 4, 1, now());
    INSERT INTO user_badges (user_id, badge_code, title_id, tier, earned_at)
        VALUES (1, 'b', 6, 1, now());
    INSERT INTO user_badge_titles (badge_id, place, title_id) SELECT max(id), 1, 14 FROM user_badges;
    INSERT INTO episode_rating_aggregates (title_id, season, episode, rating_sum, rating_count)
        VALUES (9, 1, 1, 80, 1), (15, 1, 1, 0, 0);
    INSERT INTO title_redirects (old_id, new_id) VALUES (900, 7);
    INSERT INTO title_adaptations VALUES (12, 1, 'direct', now()), (13, 10, 'direct', now());
    INSERT INTO people (id, tmdb_id, name, last_seen_at) VALUES (1, 1, 'Of the gone', NULL),
        (2, 2, 'Of the kept', NULL), (3, 3, 'Just seen', now());
    INSERT INTO title_people (title_id, person_id, role, position)
        VALUES (10, 1, 'cast', 0), (1, 2, 'cast', 0);
    INSERT INTO episodes (title_id, season, episode_number, updated_at) VALUES (10, 1, 1, now());";

#[tokio::test]
async fn only_what_nobody_keeps_is_deleted() {
    let (schema, database) = made().await;
    schema.run(TITLES).await;
    let since = Utc::now() - TimeDelta::days(30);
    let gone = database.drop_leftovers(since).await.expect("it runs");
    let left = "SELECT string_agg(id::text, ' ' ORDER BY id) FROM titles";
    assert_eq!(schema.lines(left).await, ["1 2 3 4 6 7 9 11 12 14"]);
    let people = "SELECT name FROM people ORDER BY id";
    assert_eq!(schema.lines(people).await, ["Of the kept", "Just seen"]);
    assert_eq!(gone, (5, 1));
    done((schema, database)).await;
}

#[tokio::test]
async fn a_title_somebody_took_meanwhile_stays() {
    let (schema, database) = made().await;
    schema.run(TITLES).await;
    let since = Utc::now() - TimeDelta::days(30);
    let batch = database.stale_titles(since, 0).await.expect("a batch");
    assert_eq!(batch, [5, 8, 10, 13, 15]);
    assert_eq!(database.stale_titles(since, 8).await, Ok(vec![10, 13, 15]));
    let taken = "INSERT INTO list_items (list_id, title_id, position, created_at)
        VALUES (1, 5, 2, now());
        UPDATE titles SET last_seen_at = now() WHERE id = 8;";
    schema.run(taken).await;
    let mut work = database.begin().await.expect("a transaction");
    let dropped = work.drop_stale_titles(&batch, since).await;
    assert_eq!(dropped.expect("it runs"), 3);
    work.commit().await.expect("it is kept");
    let left = "SELECT id::text FROM titles WHERE id IN (5, 8, 10, 13, 15) ORDER BY id";
    assert_eq!(schema.lines(left).await, ["5", "8"]);
    done((schema, database)).await;
}

#[tokio::test]
async fn two_scans_at_once_tell_of_an_episode_once() {
    let (schema, database) = made().await;
    schema.run(TITLES).await;
    schema
        .run("UPDATE media_items SET status = 'watching'")
        .await;
    let aired = Aired {
        season: 1,
        number: 2,
        title: "New".to_owned(),
        body: "One".to_owned(),
    };
    let tell = async || {
        let mut work = database.begin().await.expect("a transaction");
        let told = work.announce((1, 0), &aired).await.expect("it runs");
        work.commit().await.expect("it is kept");
        told.users.len()
    };
    let (one, other) = tokio::join!(tell(), tell());
    assert_eq!(one + other, 1);
    let count = "SELECT count(*)::text FROM notifications";
    assert_eq!(schema.lines(count).await, ["1"]);
    // Whoever deletes it knows of the episode all the same.
    schema.run("DELETE FROM notifications").await;
    assert_eq!(tell().await, 0);
    assert_eq!(schema.lines(count).await, ["0"]);
    done((schema, database)).await;
}

#[tokio::test]
async fn a_switch_and_an_interval_leave_each_other_alone() {
    let (schema, database) = made().await;
    let task = TaskSpec::named("title_gc").expect("a task");
    assert_eq!(TaskSpec::named("nothing"), None);
    assert!(
        TASKS
            .iter()
            .all(|task| INTERVALS.contains(&task.interval_minutes))
    );
    let state = async || {
        let state = database.task_state(task.key).await.expect("a state");
        (state.enabled, state.interval_minutes)
    };
    assert_eq!(state().await, (true, None));
    database
        .set_task_interval(task, 7)
        .await
        .expect("it is set");
    assert_eq!(state().await, (true, Some(7)));
    database.disable_task(task).await.expect("it is off");
    assert_eq!(state().await, (false, Some(7)));
    database
        .set_task_interval(task, 8)
        .await
        .expect("it is set");
    assert_eq!(state().await, (false, Some(8)));
    database.enable_task(task).await.expect("it is on");
    assert_eq!(state().await, (true, Some(8)));
    let all = database.task_states().await.expect("the states");
    let known = database.task_state(task.key).await.expect("a state");
    assert_eq!(
        all.into_iter().collect::<Vec<_>>(),
        [(task.key.to_owned(), known)]
    );
    done((schema, database)).await;
}
