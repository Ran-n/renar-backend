/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/27 21:29:42.197255
+ Revised: 	2026/12/27 22:08:51.954830
*/

//! Finishing a series marks every episode that was shown, so all of them have to be known. The
//! catalogue is asked for the seasons that aren't, one by one, and may take minutes: whoever finished
//! the series waits for a few seconds only, and the rest is fetched and marked afterwards.
//!
//! What is left is in the database (`late_seasons`), so a server that is started again goes on with
//! it. An owner who meanwhile says something else of the series ends it.

use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::{TimeDelta, Utc};
use renar_api_shared::{ApiError, App};
use renar_api_titles::{Synced, sync_seasons};
use renar_platform_database::library::Moment;
use renar_platform_database::{Entry, Title, Work};
use tokio::sync::Notify;
use tokio::task::JoinSet;

use crate::owned::NOT_FOUND;

/// How long an answer waits for seasons.
const PATIENCE: Duration = Duration::from_secs(3);
/// How long after a try that didn't get every season the next one is.
const AGAIN: TimeDelta = TimeDelta::minutes(10);
/// How long it is tried. Then what the catalogue has is all there is.
const LONGEST: TimeDelta = TimeDelta::days(1);
/// How often it is looked for what is due, besides when something new is.
const LOOK_EVERY: Duration = Duration::from_mins(1);
/// How many series are asked for at once.
const AT_ONCE: i64 = 4;

/// Tells [`keep_late_seasons`] that there is something new.
#[derive(Default)]
struct Bell(Notify);

/// Asks for the seasons of a series, for as long as an answer may wait. The one that is on its way
/// when the time is over is stored all the same.
///
/// # Errors
///
/// When the database fails.
pub async fn sync_for_an_answer(app: &App, title: &Title) -> Result<Synced, ApiError> {
    let (asker, series) = (app.clone(), title.clone());
    let until = Instant::now() + PATIENCE;
    let sync = async move { sync_seasons(&asker, &series, Some(until)).await };
    let synced = tokio::time::timeout(PATIENCE, app.to_the_end(sync)).await;
    synced.unwrap_or(Ok(Synced::Partly))
}

/// Notes that the seasons an answer didn't wait for are to be marked too. It goes before the known
/// ones are marked, so that none falls between the two; [`ring`] comes once it is committed.
///
/// # Errors
///
/// When the database fails.
pub async fn leave_the_rest(
    work: &mut Work,
    (entry, moment): (&Entry, &Moment),
    synced: Synced,
) -> Result<(), ApiError> {
    if synced == Synced::Partly {
        work.await_seasons((entry.id, entry.title.id), moment)
            .await?;
    }
    Ok(())
}

/// Has what was left looked at now.
pub fn ring(app: &App, synced: Synced) {
    if synced == Synced::Partly {
        app.memory::<Bell>().0.notify_one();
    }
}

/// Marks the episodes that came since an entry was finished. Whether there was still anything to do.
async fn mark_late(app: &App, id: i32, synced: Synced) -> Result<bool, ApiError> {
    let mut work = app.database.begin().await?;
    let entry = work.lock_entry(id).await?;
    let (Some(entry), Some(late)) = (entry, work.late_seasons(id).await?) else {
        return Ok(false);
    };
    let episodes = work.late_episodes(entry.title.id, &late).await?;
    if !episodes.is_empty() {
        let moment = late.moment(work.last_place(id).await?);
        work.mark_episodes(id, (&episodes, &moment)).await?;
        work.follow_watches(&entry).await?;
    }
    if synced == Synced::Whole || Utc::now() - late.finished_at() > LONGEST {
        work.await_no_seasons(id).await?;
    }
    work.commit().await?;
    if !episodes.is_empty() {
        app.events.publish(entry.user_id, "library_changed");
        app.watched(entry.user_id);
    }
    Ok(true)
}

/// Asks for the seasons that an entry waits for, however long it takes, and marks their episodes.
async fn catch_up(app: &App, id: i32) -> Result<(), ApiError> {
    let entry = app.database.begin().await?.entry(id.into()).await?;
    let entry = entry.ok_or(NOT_FOUND)?;
    let synced = sync_seasons(app, &entry.title, None).await?;
    if mark_late(app, id, synced).await? {
        tracing::info!("the late seasons of entry {id} are marked: {synced:?}");
    }
    Ok(())
}

/// The same; what fails is tried again later.
async fn try_to_catch_up(app: App, id: i32) {
    if let Err(error) = catch_up(&app, id).await {
        tracing::warn!("the late seasons of entry {id} wait: {error:?}");
    }
}

/// Catches up with every entry that is due.
async fn catch_up_all(app: &App) -> Result<(), ApiError> {
    loop {
        let due = app.database.take_late_seasons(Utc::now() + AGAIN, AT_ONCE);
        let due = due.await?;
        if due.is_empty() {
            return Ok(());
        }
        let mut all = JoinSet::new();
        for id in due {
            all.spawn(try_to_catch_up(app.clone(), id));
        }
        while all.join_next().await.is_some() {}
    }
}

/// The same for ever: at the start, whenever an answer left something, and once a minute.
pub async fn keep_late_seasons(app: App) {
    let bell: Arc<Bell> = app.memory();
    loop {
        if let Err(error) = catch_up_all(&app).await {
            tracing::error!("which seasons are late can't be read: {error:?}");
        }
        // Whichever comes first: the bell, or the next look.
        let _rung = tokio::time::timeout(LOOK_EVERY, bell.0.notified()).await;
    }
}
