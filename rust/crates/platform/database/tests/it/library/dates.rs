/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:01:23.322861
+ Revised: 	2026/12/25 17:01:23.322861
*/

//! Giving watches other dates, and the history of statuses.

use chrono::{DateTime, TimeZone, Utc};
use renar_model_library::Status;
use renar_platform_database::library::{Dating, Moment, Origin, Scope};

use super::{PEOPLE, a_series, add, new};
use crate::{done, made};

fn at(day: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2021, 3, day, 12, 0, 0).unwrap()
}

fn edited(day: u32) -> Moment {
    Moment {
        at: at(day),
        origin: Origin::Edited,
        ..Moment::now(Some(60))
    }
}

/// A first watch of episode 1 on day 10 and a rewatch on day 20, graded 40 and 90.
const WATCHED: &str =
    "INSERT INTO episode_watches (media_item_id, season, episode, watched_at, rating)
        VALUES (1, 1, 1, '2021-03-10 12:00Z', 90);
    INSERT INTO watch_events (media_item_id, season, episode, watched_at, rating, is_initial)
        VALUES (1, 1, 1, '2021-03-10 12:00Z', 40, true), (1, 1, 1, '2021-03-20 12:00Z', 90, NULL);";

#[tokio::test]
async fn a_date_keeps_the_first_watch_before_the_rewatches() {
    let (schema, database) = made().await;
    schema.run(PEOPLE).await;
    let mut work = database.begin().await.expect("a transaction");
    let title = a_series(&mut work).await;
    let entry = add(&mut work, &new(1, title)).await;
    work.commit().await.expect("a commit");
    schema.run(WATCHED).await;
    let mut work = database.begin().await.expect("a transaction");
    let of = (entry.id, (1, 1));
    let late = work.set_first_watch(of, &edited(21)).await.expect("a look");
    assert!(matches!(late, Dating::Refused(_)), "{late:?}");
    let none = work.set_first_watch((entry.id, (1, 2)), &edited(5)).await;
    assert_eq!(none.expect("a look"), Dating::NotWatched);
    let scope = Scope::Episode(1, 1);
    let rewatch = work
        .latest_rewatch((entry.id, scope))
        .await
        .expect("a look");
    let rewatch = rewatch.expect("one");
    let of = (entry.id, &rewatch);
    let early = work.set_event_date(of, &edited(9)).await.expect("a look");
    assert!(matches!(early, Dating::Refused(_)), "{early:?}");
    // Dated after the rewatch's old day, the rewatch stays the newest and keeps the grade.
    let moved = work.set_event_date(of, &edited(25)).await.expect("a look");
    assert_eq!(moved, Dating::Done);
    let moved = work.set_first_watch((entry.id, (1, 1)), &edited(24)).await;
    assert_eq!(moved.expect("a look"), Dating::Done);
    let row = work.episode_watch(entry.id, (1, 1)).await.expect("a look");
    let row = row.expect("it");
    assert_eq!((row.watched_at, row.rating), (Some(at(24)), Some(90)));
    let entry = work
        .entry(entry.id.into())
        .await
        .expect("a look")
        .expect("it");
    assert_eq!(entry.last_watched_at, Some(at(25)));
    work.commit().await.expect("a commit");
    done((schema, database)).await;
}

#[tokio::test]
async fn a_watch_taken_away_takes_its_date_and_its_grade() {
    let (schema, database) = made().await;
    schema.run(PEOPLE).await;
    let mut work = database.begin().await.expect("a transaction");
    let title = a_series(&mut work).await;
    let id = add(&mut work, &new(1, title)).await.id;
    work.commit().await.expect("a commit");
    schema.run(WATCHED).await;
    schema
        .run("DELETE FROM watch_events WHERE is_initial IS NULL")
        .await;
    let mut work = database.begin().await.expect("a transaction");
    work.sync_rating((id, Scope::Episode(1, 1)))
        .await
        .expect("it");
    let row = work.episode_watch(id, (1, 1)).await.expect("a look");
    assert_eq!(row.expect("it").rating, Some(40));
    work.refresh_last_watched(id).await.expect("it");
    let entry = work.entry(id.into()).await.expect("a look").expect("it");
    assert_eq!(entry.last_watched_at, Some(at(10)));
    work.commit().await.expect("a commit");
    schema
        .run("DELETE FROM watch_events; DELETE FROM episode_watches")
        .await;
    let mut work = database.begin().await.expect("a transaction");
    // A count that was typed in keeps its date; without one the date goes.
    let mut entry = work.entry(id.into()).await.expect("a look").expect("it");
    entry.episodes_watched = 3;
    work.reset_last_watched(&entry).await.expect("it");
    work.refresh_last_watched(id).await.expect("it");
    let kept = work.entry(id.into()).await.expect("a look").expect("it");
    assert_eq!(kept.last_watched_at, Some(at(10)));
    entry.episodes_watched = 0;
    work.reset_last_watched(&entry).await.expect("it");
    let gone = work.entry(id.into()).await.expect("a look").expect("it");
    assert_eq!(gone.last_watched_at, None);
    drop(work);
    done((schema, database)).await;
}

#[tokio::test]
async fn an_import_dates_or_replaces_the_history() {
    let (schema, database) = made().await;
    schema.run(PEOPLE).await;
    let mut work = database.begin().await.expect("a transaction");
    let title = a_series(&mut work).await;
    let id = add(&mut work, &new(1, title)).await.id;
    work.date_latest_status(id, None).await.expect("no date");
    let history = work.status_history(id, (10, 0)).await.expect("a list");
    assert_eq!(history, [("want_to_watch".to_owned(), None)]);
    work.date_latest_status(id, Some(at(1)))
        .await
        .expect("a date");
    let history = work.status_history(id, (10, 0)).await.expect("a list");
    assert_eq!(history, [("want_to_watch".to_owned(), Some(at(1)))]);
    let rows = [(Status::Watching, None), (Status::Completed, Some(at(2)))];
    work.replace_history(id, &rows).await.expect("it");
    let history = work.status_history(id, (1, 0)).await.expect("a list");
    assert_eq!(history, [("completed".to_owned(), Some(at(2)))]);
    let older = work.status_history(id, (10, 1)).await.expect("a list");
    assert_eq!(older, [("watching".to_owned(), None)]);
    drop(work);
    done((schema, database)).await;
}
