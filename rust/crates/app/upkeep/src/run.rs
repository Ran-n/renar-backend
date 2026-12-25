/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:37:27.898625
+ Revised: 	2026/12/25 18:39:39.351801
*/

//! Doing each task again and again, and writing down how it went.
//!
//! Every task has a loop of its own: one that takes long or fails holds no other up, and is tried
//! again after its interval.

use std::panic::AssertUnwindSafe;
use std::pin::Pin;
use std::time::Duration;

use chrono::{TimeDelta, Utc};
use futures_util::FutureExt;
use renar_api_shared::{ApiError, App};
use renar_platform_database::upkeep::TaskSpec;
use renar_platform_database::{Failure, Outcome, TaskState};

use crate::{accounts, books, exports, films, links, series, unmatched};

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
    let (titles, people) = app.database.drop_leftovers(since).await?;
    Ok(format!("{titles} titles and {people} people deleted"))
}

/// Every task, in the order they start: its name, how the panel words a failure, and its work.
const ALL: [(&str, &str, Start); 11] = [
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

    /// Does it for ever, from a moment after the start on.
    pub async fn keep(self, app: App) {
        let mut known = None;
        tokio::time::sleep(AFTER_START).await;
        loop {
            self.turn(&app, &mut known).await;
            let minutes = self.state(&app, &mut known).await.interval_minutes;
            let minutes = minutes.unwrap_or(self.spec.interval_minutes).max(1);
            tokio::time::sleep(Duration::from_mins(minutes.unsigned_abs().into())).await;
        }
    }

    /// What an operator chose for it. While that can't be read the last answer counts; without
    /// any, the task is off, so one that was turned off never runs for want of a database.
    async fn state(&self, app: &App, known: &mut Option<TaskState>) -> TaskState {
        match app.database.task_state(self.key()).await {
            Ok(state) => *known = Some(state),
            Err(failure) => {
                app.database.heal(&failure);
                tracing::error!(
                    "whether {} is on can't be read, the last answer stays: {failure}",
                    self.key()
                );
            }
        }
        known.unwrap_or(TaskState {
            enabled: false,
            interval_minutes: None,
        })
    }

    /// One turn: does it, unless it is off, and writes down how it went.
    pub async fn turn(&self, app: &App, known: &mut Option<TaskState>) {
        let key = self.key();
        if !self.state(app, known).await.enabled {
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

    use super::tasks;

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
