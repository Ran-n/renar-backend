/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/28 08:29:07.923923
+ Revised: 	2026/12/28 08:29:07.923923
*/

//! When a series counts as finished: by the day of whoever marks, and by the marks that are left.

use chrono::{Days, NaiveDate, TimeDelta, Utc};
use renar_model_library::Cause;
use renar_platform_database::{Database, Entry, Moment, Work};
use renar_test_database::TestSchema;

use crate::shared_out::WATCHING;
use crate::{done, made};

/// It ended, and its first two episodes are out.
const ENDED: &str = "UPDATE titles SET show_status = 'Ended';
    UPDATE episodes SET air_date = '2020-01-01' WHERE episode_number < 3;";
const STATUSES: &str = "SELECT string_agg(status::text, ' ' ORDER BY id) FROM media_items";

async fn a_series() -> (TestSchema, Database) {
    let (schema, database) = made().await;
    schema.run(WATCHING).await;
    schema.run(ENDED).await;
    (schema, database)
}

async fn held(work: &mut Work, entry: i32) -> Entry {
    work.lock_entry(entry).await.expect("a look").expect("it")
}

/// Has every entry looked at in the background.
async fn settle(database: &Database) {
    let mut work = database.begin().await.expect("a transaction");
    work.settle_entries(1).await.expect("it is noted");
    work.commit().await.expect("a commit");
    while database.settle_step(1).await.expect("it runs") {}
}

/// Entry 3 has every episode marked, and then its catalogue lists the third no longer.
#[tokio::test]
async fn a_mark_that_isnt_listed_doesnt_finish_a_series_for_one_that_is_taken_off() {
    let (schema, database) = a_series().await;
    let gone = "UPDATE media_items SET status = 'completed' WHERE id = 3;
        DELETE FROM episodes WHERE episode_number = 3";
    schema.run(gone).await;
    settle(&database).await;
    let mut work = database.begin().await.expect("a transaction");
    let entry = held(&mut work, 3).await;
    assert_eq!(entry.status.name(), "completed", "nothing was taken off");
    let unmarked = work.unmark_episodes(3, (1, &[2])).await;
    assert!(unmarked.expect("it goes"));
    let today = (Cause::Unmarking, Utc::now().date_naive());
    let followed = work.follow_watches(&entry, today).await;
    followed.expect("it follows");
    assert_eq!(held(&mut work, 3).await.status.name(), "watching");
    drop(work);
    done((schema, database)).await;
}

async fn airs(schema: &TestSchema, day: NaiveDate) {
    let airs = format!("UPDATE episodes SET air_date = '{day}' WHERE episode_number = 3");
    schema.run(&airs).await;
}

/// Where entry 2's owner is it is tomorrow already, and the third episode is out.
#[tokio::test]
async fn an_episode_out_where_its_viewer_is_is_one_to_see() {
    let (schema, database) = a_series().await;
    let today = Utc::now().date_naive();
    let there = today + Days::new(1);
    airs(&schema, there).await;
    let mut work = database.begin().await.expect("a transaction");
    let entry = held(&mut work, 2).await;
    for (day, seasons, status) in [(there, vec![], "watching"), (today, vec![1], "completed")] {
        let complete = work.completed_seasons(&entry, (Some(1), day)).await;
        assert_eq!(complete.expect("a look"), seasons, "{day}");
        let follow = work.follow_watches(&entry, (Cause::Marking, day));
        follow.await.expect("it follows");
        assert_eq!(held(&mut work, 2).await.status.name(), status, "{day}");
    }
    drop(work);
    done((schema, database)).await;
}

/// Nobody's clock is known in the background: one with an episode left somewhere isn't finished, and one
/// that is finished isn't opened for an episode that isn't out everywhere.
#[tokio::test]
async fn the_background_goes_by_the_clock_that_changes_least() {
    let (schema, database) = a_series().await;
    let today = Utc::now().date_naive();
    let furthest = (Utc::now() + TimeDelta::hours(14)).date_naive();
    schema
        .run("UPDATE media_items SET status = 'completed' WHERE id = 2")
        .await;
    airs(&schema, today + Days::new(1)).await;
    settle(&database).await;
    // The first episode is all that entry 1 saw. 5 says it finished it, without a mark.
    let expected = "watching completed completed completed completed";
    assert_eq!(schema.lines(STATUSES).await, [expected]);
    schema
        .run("UPDATE media_items SET status = 'watching' WHERE id = 2")
        .await;
    airs(&schema, furthest).await;
    settle(&database).await;
    let expected = "watching watching completed completed completed";
    assert_eq!(schema.lines(STATUSES).await, [expected]);
    done((schema, database)).await;
}

/// It was finished before its episodes were known: it stays so until they are marked.
#[tokio::test]
async fn a_finished_series_that_waits_for_its_episodes_stays_finished() {
    let (schema, database) = a_series().await;
    schema
        .run("UPDATE media_items SET status = 'completed' WHERE id = 1")
        .await;
    let mut work = database.begin().await.expect("a transaction");
    let entry = held(&mut work, 1).await;
    let moment = Moment::now(None);
    work.await_seasons(1, &moment).await.expect("it is noted");
    let follow = work.follow_watches(&entry, (Cause::Marking, moment.day()));
    follow.await.expect("it follows");
    work.commit().await.expect("a commit");
    settle(&database).await;
    let first = "SELECT status::text FROM media_items WHERE id = 1";
    assert_eq!(schema.lines(first).await, ["completed"]);
    let mut work = database.begin().await.expect("a transaction");
    work.await_no_seasons(1).await.expect("it is forgotten");
    work.commit().await.expect("a commit");
    settle(&database).await;
    assert_eq!(schema.lines(first).await, ["watching"]);
    done((schema, database)).await;
}
