/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/27 21:29:42.197255
+ Revised: 	2026/12/28 08:29:09.148697
*/

//! Finishing a series marks every episode that was shown, so all of them have to be known. The
//! catalogue is asked for the seasons that aren't, one by one, and may take minutes: whoever finished
//! the series waits for a few seconds only, and the rest is fetched and marked afterwards.
//!
//! A series that `TheTVDB` lent its episodes to is marked whole or not at all: its own catalogue numbers
//! them in another way, and marks in both would stay. Until all of its own are there the entry is only
//! finished, which says already that nothing is left to see.
//!
//! What is left is in the database (`late_seasons`), so a server that is started again goes on with
//! it. An owner who meanwhile says something else of the series ends it, and so does one who takes the
//! mark off an episode.

use std::sync::Arc;
use std::time::Duration;

use chrono::{TimeDelta, Utc};
use renar_api_shared::{ApiError, App};
use renar_api_titles::{Synced, sync_series, try_lent_again};
use renar_model_library::Cause;
use renar_platform_database::library::{Moment, Origin};
use renar_platform_database::{Entry, Work};
use tokio::sync::Notify;
use tokio::task::JoinSet;

use crate::owned::NOT_FOUND;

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

/// Marks every episode of a finished series that was shown, and notes that the seasons an answer didn't
/// wait for are to be marked too. The note goes first, so that none falls between the two; [`ring`]
/// comes once it is committed.
///
/// # Errors
///
/// When the database fails.
pub async fn mark_finished(
    work: &mut Work,
    (entry, moment): (&Entry, &Moment),
    synced: Synced,
) -> Result<(), ApiError> {
    if synced == Synced::Partly {
        work.await_seasons(entry.id, moment).await?;
        if work.borrows_episodes(entry.title.id).await? {
            return Ok(());
        }
    }
    let today = moment.day();
    let shown = work.shown_list(entry.title.id, today).await?;
    if shown.is_empty() {
        return Ok(());
    }
    let moment = Moment {
        origin: Origin::Bulk,
        place: work.last_place(entry.id).await?,
        ..moment.clone()
    };
    work.mark_episodes(entry.id, (&shown, &moment)).await?;
    // As it is now: it was finished since it was read.
    let entry = work.entry(entry.id.into()).await?.ok_or(NOT_FOUND)?;
    let follow = work.follow_watches(&entry, (Cause::Marking, today));
    Ok(follow.await?)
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
    let title = entry.title.id;
    let is_over = synced == Synced::Whole || Utc::now() - late.finished_at() > LONGEST;
    if !is_over && work.borrows_episodes(title).await? {
        return Ok(false);
    }
    if is_over {
        work.await_no_seasons(id).await?;
    }
    let episodes = work.late_episodes((id, title), &late).await?;
    if !episodes.is_empty() {
        let moment = late.moment(work.last_place(id).await?);
        work.mark_episodes(id, (&episodes, &moment)).await?;
        // One may have come out since.
        let today = late.day().max(Utc::now().date_naive());
        let follow = work.follow_watches(&entry, (Cause::Marking, today));
        follow.await?;
    } else if is_over {
        // It was passed over as long as it waited.
        work.settle_entries(title).await?;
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
    try_lent_again(app, entry.title.id).await?;
    let synced = sync_series(app, &entry.title, None).await?;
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
