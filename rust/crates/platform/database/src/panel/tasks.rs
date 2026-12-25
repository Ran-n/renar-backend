/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:34:03.227935
+ Revised: 	2026/12/25 18:34:03.227935
*/

//! The chores done every so often, as the panel shows and sets them.

use chrono::{DateTime, Utc};
use sqlx::FromRow;

use crate::{Result, Work};

/// How a chore is set and how it went. One that was never touched has no row.
#[derive(Debug, Clone, FromRow)]
pub struct TaskRun {
    /// Its name.
    pub task_key: String,
    /// Whether it is done at all.
    pub enabled: bool,
    /// Minutes between two runs, when an admin chose them.
    pub interval_minutes: Option<i32>,
    /// When the last run ended.
    pub last_finished_at: Option<DateTime<Utc>>,
    /// `ok`, `error` or `skipped`.
    pub last_status: Option<String>,
    /// What it did.
    pub last_detail: String,
}

/// What an admin sets about a chore.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskChange {
    /// It is done.
    On,
    /// It isn't.
    Off,
    /// So many minutes are between two runs.
    Every(i64),
}

impl Work {
    /// Every chore that was set or done.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn task_runs(&mut self) -> Result<Vec<TaskRun>> {
        let list = "SELECT task_key, enabled, interval_minutes, last_finished_at, last_status,
            last_detail FROM periodic_task_runs";
        Ok(sqlx::query_as(list).fetch_all(&mut *self.0).await?)
    }

    /// Sets a chore.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn set_task(&mut self, key: &str, change: TaskChange) -> Result<()> {
        let set = match change {
            TaskChange::On => {
                "INSERT INTO periodic_task_runs (task_key, enabled) VALUES ($1, true)
                    ON CONFLICT (task_key) DO UPDATE SET enabled = true"
            }
            TaskChange::Off => {
                "INSERT INTO periodic_task_runs (task_key, enabled) VALUES ($1, false)
                    ON CONFLICT (task_key) DO UPDATE SET enabled = false"
            }
            TaskChange::Every(_) => {
                "INSERT INTO periodic_task_runs (task_key, interval_minutes)
                    VALUES ($1, $2::bigint::integer) ON CONFLICT (task_key)
                    DO UPDATE SET interval_minutes = excluded.interval_minutes"
            }
        };
        let mut set = sqlx::query(set).bind(key);
        if let TaskChange::Every(minutes) = change {
            set = set.bind(minutes);
        }
        set.execute(&mut *self.0).await?;
        Ok(())
    }
}
