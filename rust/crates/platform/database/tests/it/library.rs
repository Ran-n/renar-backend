/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:08.420400
+ Revised: 	2026/12/29 18:33:57.186273
*/

//! Entries, and what their owners watched.

mod dates;
mod finished;
mod listing;
mod order;
mod positions;

use chrono::{NaiveDate, Utc};
use renar_model_library::{Cause, Status};
use renar_model_titles::Kind;
use renar_platform_database::library::Eyes;
use renar_platform_database::{
    Entry, Moment, NewEntry, NewEpisode, Notice, Origin, Scope, TitleSpec, Work,
};

use crate::{done, made};

pub(super) const PEOPLE: &str =
    "INSERT INTO users (id, username, username_key, email, password_hash, created_at)
    VALUES (1, 'ana', 'ana', 'ana@example.com', 'x', now()),
        (2, 'bea', 'bea', 'bea@example.com', 'x', now());";

pub(super) fn episode(number: i32, year: i32) -> NewEpisode {
    NewEpisode {
        season: 1,
        number,
        name: Some(format!("Part {number}")),
        air_date: NaiveDate::from_ymd_opt(year, 1, 1),
        runtime: None,
    }
}

/// A series with two episodes that were shown and one that wasn't yet.
pub(super) async fn a_series(work: &mut Work) -> i32 {
    let spec = TitleSpec {
        kind: Kind::Series,
        title: "Larkhollow".to_owned(),
        genres: vec!["Mystery".to_owned(), "Drama".to_owned()],
        ..TitleSpec::default()
    };
    let title = work.find_or_create_title(&spec).await.expect("a title").id;
    let episodes = [episode(1, 2020), episode(2, 2020), episode(3, 2900)];
    work.store_episodes(title, &episodes).await.expect("them");
    title
}

pub(super) fn new(user_id: i32, title_id: i32) -> NewEntry {
    NewEntry {
        user_id,
        title_id,
        status: Status::WantToWatch,
        ..NewEntry::default()
    }
}

pub(super) async fn add(work: &mut Work, new: &NewEntry) -> Entry {
    let id = work.add_entry(new).await.expect("an entry").expect("one");
    work.lock_entry(id).await.expect("a look").expect("it")
}

#[tokio::test]
async fn a_title_is_added_once_and_the_entry_counts_who_had_it() {
    let (schema, database) = made().await;
    schema.run(PEOPLE).await;
    let mut work = database.begin().await.expect("a transaction");
    let title = a_series(&mut work).await;
    let first = add(&mut work, &new(1, title)).await;
    assert_eq!(work.add_entry(&new(1, title)).await.expect("a look"), None);
    let second = add(&mut work, &new(2, title)).await;
    let found = work.entry_of(2, title).await.expect("a look");
    assert_eq!(found, Some(second.id));
    let sheets = work
        .sheets(
            vec![second.clone(), first.clone()],
            (Eyes::Owner, Utc::now().date_naive()),
        )
        .await;
    let sheets = sheets.expect("sheets");
    assert_eq!(sheets[0].entry.id, second.id);
    for sheet in &sheets {
        assert_eq!(sheet.genres, ["Drama", "Mystery"]);
        assert_eq!(sheet.position.next_name.as_deref(), Some("Part 1"));
        assert!(sheet.edition.is_none());
    }
    work.commit().await.expect("a commit");
    let counts = "SELECT user_id || ' ' || renar_trackers_at_add FROM media_items ORDER BY user_id";
    assert_eq!(schema.lines(counts).await, ["1 0", "2 1"]);
    done((schema, database)).await;
}

#[tokio::test]
async fn an_entry_follows_the_episodes_that_are_marked() {
    let (schema, database) = made().await;
    schema.run(PEOPLE).await;
    let mut work = database.begin().await.expect("a transaction");
    let title = a_series(&mut work).await;
    let entry = add(&mut work, &new(1, title)).await;
    let moment = Moment {
        origin: Origin::Bulk,
        ..Moment::now(Some(60))
    };
    let shown = work.shown_list(&entry, &moment).await.expect("a list");
    assert_eq!(shown, [(1, 1), (1, 2)]);
    for episodes in [&shown[..1], &shown[..], &shown[..]] {
        let marked = work.mark_episodes(entry.id, (episodes, &moment)).await;
        marked.expect("they are marked");
    }
    let today = (Cause::Marking, moment.day());
    let followed = work.follow_watches(&entry, today).await;
    followed.expect("it follows");
    let entry = work.entry(entry.id.into()).await.expect("a look");
    let entry = entry.expect("it");
    assert_eq!(
        (entry.current_season, entry.current_episode),
        (Some(1), Some(2))
    );
    assert_eq!(entry.episodes_watched, 2);
    assert_ne!(entry.status, Status::WantToWatch);
    let since = entry.last_watched_at.map(|at| Utc::now() - at);
    assert!(since.is_some_and(|since| since.num_minutes() == 0));
    work.commit().await.expect("a commit");
    let events =
        "SELECT episode || ' ' || date_origin || ' ' || utc_offset_minutes || ' ' || is_initial
        FROM watch_events ORDER BY episode";
    assert_eq!(
        schema.lines(events).await,
        ["1 bulk 60 true", "2 bulk 60 true"]
    );
    done((schema, database)).await;
}

#[tokio::test]
async fn a_grade_is_on_the_newest_event_and_its_copy() {
    let (schema, database) = made().await;
    schema.run(PEOPLE).await;
    let mut work = database.begin().await.expect("a transaction");
    let title = a_series(&mut work).await;
    let entry = add(&mut work, &new(1, title)).await.id;
    let moment = Moment::now(None);
    let marked = work.mark_episodes(entry, (&[(1, 1)], &moment)).await;
    marked.expect("it is marked");
    let part = Scope::Episode(1, 1);
    // Taking away a grade that isn't there makes no watch; giving one does.
    for (scope, rating) in [
        (Scope::Whole, None),
        (part, Some(70)),
        (Scope::Whole, Some(90)),
    ] {
        work.grade((entry, scope), rating).await.expect("a grade");
    }
    work.commit().await.expect("a commit");
    let events = "SELECT coalesce(episode, 0) || ' ' || rating FROM watch_events ORDER BY rating";
    assert_eq!(schema.lines(events).await, ["1 70", "0 90"]);
    let copies =
        "SELECT rating::text FROM episode_watches UNION ALL SELECT rating::text FROM media_items";
    assert_eq!(schema.lines(copies).await, ["70", "90"]);
    done((schema, database)).await;
}

#[tokio::test]
async fn a_watch_is_taken_to_be_where_the_last_one_was() {
    let (schema, database) = made().await;
    schema.run(PEOPLE).await;
    let mut work = database.begin().await.expect("a transaction");
    let title = a_series(&mut work).await;
    let entry = add(&mut work, &new(1, title)).await.id;
    let nowhere = work.last_place(entry).await.expect("a look");
    assert_eq!(nowhere.screen, None);
    let mut moment = Moment::now(None);
    moment.place.screen = Some("tv".to_owned());
    let marked = work.mark_episodes(entry, (&[(1, 1)], &moment)).await;
    marked.expect("it is marked");
    let later = Moment::now(None);
    let marked = work.mark_episodes(entry, (&[(1, 2)], &later)).await;
    marked.expect("it is marked");
    let place = work.last_place(entry).await.expect("a look");
    assert_eq!(place.screen.as_deref(), Some("tv"));
    drop(work);
    done((schema, database)).await;
}

#[tokio::test]
async fn a_notification_waits_unread() {
    let (schema, database) = made().await;
    schema.run(PEOPLE).await;
    let mut work = database.begin().await.expect("a transaction");
    let told = Notice {
        kind: "badge",
        title: "A badge",
        body: "For a first film.",
        ..Notice::default()
    };
    work.notify(2, &told).await.expect("they are told");
    work.commit().await.expect("a commit");
    let kept = "SELECT user_id || ' ' || kind || ' ' || read FROM notifications";
    assert_eq!(schema.lines(kept).await, ["2 badge false"]);
    done((schema, database)).await;
}
