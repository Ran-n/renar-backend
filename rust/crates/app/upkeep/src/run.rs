/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:37:27.898625
+ Revised: 	2026/12/29 17:07:25.890207
*/

//! Doing each task again and again, and writing down how it went.
//!
//! Every task has a loop of its own: one that takes long or fails holds no other up, and is tried
//! again after its interval. It is woken when an operator switches it or gives it another interval.

use std::panic::AssertUnwindSafe;
use std::pin::Pin;
use std::time::Duration;

use chrono::{TimeDelta, Utc};
use futures_util::FutureExt;
use renar_api_shared::{ApiError, App, Swept};
use renar_platform_database::upkeep::TaskSpec;
use renar_platform_database::{Failure, Outcome, TaskState};
use tokio::time::Instant;

use crate::{accounts, books, exports, films, leaks, links, series, unmatched};

/// Lets the server finish starting first.
const AFTER_START: Duration = Duration::from_secs(15);
const TITLES_KEPT: TimeDelta = TimeDelta::days(30);

/// Why a run didn't get through, for the log.
#[derive(Debug, thiserror::Error)]
pub(crate) enum Failed {
    /// The database failed.
    #[error("the database failed: {0}")]
    Database(#[from] Failure),
    /// Something else did.
    #[error("{0}")]
    Told(String),
}

impl From<ApiError> for Failed {
    fn from(error: ApiError) -> Self {
        match error {
            ApiError::Database(failure) => Self::Database(failure),
            other => Self::Told(format!("{other:?}")),
        }
    }
}

/// What a run did, for the panel.
pub(crate) type Done = Result<String, Failed>;
type Work = Pin<Box<dyn Future<Output = Done> + Send>>;
type Start = fn(App) -> Work;

/// A periodic task.
#[derive(Debug, Clone, Copy)]
pub struct Task {
    spec: &'static TaskSpec,
    /// What the panel says of a run that failed.
    failed: &'static str,
    work: Start,
}

/// How the panel words a failure.
macro_rules! failed {
    ($what:literal) => {
        concat!($what, " failed, see server logs")
    };
}

async fn drop_leftovers(app: App) -> Done {
    let since = Utc::now() - TITLES_KEPT;
    let titles = app.database.drop_leftovers(since).await;
    // Titles that can't be deleted keep no picture.
    let pictures = app.sweep_pictures().await;
    let ((titles, people), Swept { unhung, unknown }) = (titles?, pictures?);
    Ok(format!(
        "{titles} titles and {people} people deleted, {unhung} pictures that hung nowhere and \
         {unknown} files without one"
    ))
}

/// The task that may have nobody to ask.
const LEAKS: &str = "leak_check";

/// Every task, in the order they start: its name, how the panel words a failure, and its work.
const ALL: [(&str, &str, Start); 12] = [
    ("adaptations_refresh", failed!("run"), |app| {
        Box::pin(links::refresh_oldest(app))
    }),
    ("book_edition_guess", failed!("run"), |app| {
        Box::pin(books::guess_editions(app))
    }),
    ("episode_check", failed!("check"), |app| {
        Box::pin(series::check_episodes(app))
    }),
    ("episode_history_sync", failed!("sync"), |app| {
        Box::pin(series::sync_history(app))
    }),
    (LEAKS, failed!("check"), |app| Box::pin(leaks::check(app))),
    ("film_check", failed!("check"), |app| {
        Box::pin(films::check_upcoming(app))
    }),
    ("tmdb_metadata_resync", failed!("resync"), |app| {
        Box::pin(films::resync(app))
    }),
    ("unmatched_title_retry", failed!("retry"), |app| {
        Box::pin(unmatched::retry(app))
    }),
    ("email_confirmation_cleanup", failed!("cleanup"), |app| {
        Box::pin(accounts::drop_unconfirmed(app))
    }),
    ("export_cleanup", failed!("cleanup"), |app| {
        Box::pin(exports::drop_expired(app))
    }),
    ("title_gc", failed!("cleanup"), |app| {
        Box::pin(drop_leftovers(app))
    }),
    ("account_purge", failed!("purge"), |app| {
        Box::pin(accounts::purge(app))
    }),
];

/// Every task, in the order they start. The guard forgets old offences on its own.
#[must_use]
pub fn tasks() -> Vec<Task> {
    let task = |(key, failed, work)| {
        let spec = TaskSpec::named(key)?;
        Some(Task { spec, failed, work })
    };
    ALL.into_iter().filter_map(task).collect()
}

impl Task {
    /// Its name in the database.
    #[must_use]
    pub const fn key(&self) -> &'static str {
        self.spec.key
    }

    /// Does it for ever, from a moment after the start on: at once, and then each time its interval has
    /// passed since the last time, as it is chosen at that moment.
    pub async fn keep(self, app: App) {
        let mut chosen = app.chosen_task(self.key());
        let mut ended: Option<Instant> = None;
        tokio::time::sleep(AFTER_START).await;
        loop {
            let since = ended.map(|ended| ended.elapsed());
            match self.left(chosen.now(), since) {
                Some(Duration::ZERO) => {
                    self.turn(&app).await;
                    self.go_on(&app).await;
                    ended = Some(Instant::now());
                }
                Some(left) => {
                    // Whichever comes first: its time, or another choice.
                    let _chosen = tokio::time::timeout(left, chosen.change()).await;
                }
                None => chosen.change().await,
            }
        }
    }

    /// Never comes back when it has nobody to ask: it said why, and only a restart brings other settings.
    async fn go_on(&self, app: &App) {
        if self.key() == LEAKS && app.leaks.is_err() {
            std::future::pending::<()>().await;
        }
    }

    /// How long until it is to be done, when it was last done so long ago. None while it is off.
    fn left(&self, chosen: TaskState, since: Option<Duration>) -> Option<Duration> {
        if !chosen.enabled {
            return None;
        }
        let minutes = chosen
            .interval_minutes
            .unwrap_or(self.spec.interval_minutes);
        let interval = Duration::from_mins(minutes.max(1).unsigned_abs().into());
        Some(since.map_or(Duration::ZERO, |since| interval.saturating_sub(since)))
    }

    /// One turn: does it, unless it is off, and writes down how it went.
    pub async fn turn(&self, app: &App) {
        let key = self.key();
        if !app.chosen_task(key).now().enabled {
            tracing::info!("{key} skipped: disabled");
            return;
        }
        let started = Utc::now();
        let done = AssertUnwindSafe((self.work)(app.clone()))
            .catch_unwind()
            .await;
        let done = done.unwrap_or_else(|_| Err(Failed::Told("it panicked".to_owned())));
        let (status, detail) = match done {
            Ok(detail) => {
                tracing::info!("{key} done: {detail}");
                ("ok", detail)
            }
            Err(failed) => {
                if let Failed::Database(failure) = &failed {
                    app.database.heal(failure);
                }
                tracing::error!("{key} failed: {failed}");
                ("error", self.failed.to_owned())
            }
        };
        let outcome = Outcome {
            started,
            status,
            detail,
        };
        if let Err(failure) = app.database.record_run(key, &outcome).await {
            app.database.heal(&failure);
            tracing::error!("how {key} went can't be written down: {failure}");
        }
    }
}

#[cfg(test)]
mod tests {
    use renar_platform_database::upkeep::TASKS;

    use super::*;

    const HOUR: Duration = Duration::from_hours(1);

    #[test]
    fn a_new_interval_counts_from_the_last_run_and_a_switch_at_once() {
        let task = tasks().into_iter().find(|task| task.key() == "title_gc");
        let task = task.expect("a task");
        let chosen = |enabled, interval_minutes| TaskState {
            enabled,
            interval_minutes,
        };
        let usual = chosen(true, None);
        assert_eq!(task.left(usual, None), Some(Duration::ZERO), "at the start");
        assert_eq!(task.left(usual, Some(HOUR)), Some(HOUR * 23));
        // Every week, and then every two hours.
        let weekly = chosen(true, Some(10080));
        assert_eq!(task.left(weekly, Some(HOUR)), Some(HOUR * 167));
        let often = chosen(true, Some(120));
        assert_eq!(task.left(often, Some(HOUR)), Some(HOUR));
        assert_eq!(task.left(often, Some(HOUR * 3)), Some(Duration::ZERO));
        let off = chosen(false, Some(120));
        assert_eq!(task.left(off, Some(HOUR * 3)), None);
        assert_eq!(task.left(off, None), None);
    }

    #[test]
    fn every_task_but_the_guards_is_done_here() {
        let mut done: Vec<_> = tasks().iter().map(super::Task::key).collect();
        done.push("strike_cleanup");
        done.sort_unstable();
        let mut listed = TASKS.map(|task| task.key);
        listed.sort_unstable();
        assert_eq!(done, listed);
    }
}
