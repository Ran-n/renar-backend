/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:34:03.227935
+ Revised: 	2026/12/25 19:30:17.719084
*/

//! The chores done every so often, as the panel shows them. [`crate::upkeep`] has which there are
//! and what sets them.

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

impl Work {
    /// Every chore that was set or done.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn task_runs(&mut self) -> Result<Vec<TaskRun>> {
        let list = "SELECT task_key, enabled, interval_minutes, last_finished_at, last_status,
            last_detail FROM periodic_task_runs";
        Ok(sqlx::query_as(list).fetch_all(&mut *self.0).await?)
    }
}
