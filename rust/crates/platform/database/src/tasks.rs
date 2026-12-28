/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:54.744535
+ Revised: 	2026/12/28 04:41:28.134065
*/

//! The chores done every so often: whether an admin left them on, how often, and how they went.

use std::collections::HashMap;

use chrono::{DateTime, Utc};

use crate::{Database, Result};

/// Whether and how often a chore is done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TaskState {
    /// Whether it is done at all.
    pub enabled: bool,
    /// Minutes between two runs, when an admin chose them.
    pub interval_minutes: Option<i32>,
}

/// How a run went.
#[derive(Debug, Clone)]
pub struct Outcome {
    /// When it began.
    pub started: DateTime<Utc>,
    /// `ok` or `error`.
    pub status: &'static str,
    /// What it did, for the panel.
    pub detail: String,
}

impl Database {
    /// The state of a chore; one never touched is on.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn task_state(&self, key: &str) -> Result<TaskState> {
        let read = "SELECT enabled, interval_minutes FROM periodic_task_runs WHERE task_key = $1";
        let found = sqlx::query_as(read)
            .bind(key)
            .fetch_optional(&self.pool)
            .await?;
        let (enabled, interval_minutes) = found.unwrap_or((true, None));
        Ok(TaskState {
            enabled,
            interval_minutes,
        })
    }

    /// The states of all chores that were ever touched, by their names. The others are on.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn task_states(&self) -> Result<HashMap<String, TaskState>> {
        let read = "SELECT task_key, enabled, interval_minutes FROM periodic_task_runs";
        let states: Vec<(String, bool, Option<i32>)> =
            sqlx::query_as(read).fetch_all(&self.pool).await?;
        let states = states.into_iter().map(|(key, enabled, interval_minutes)| {
            let state = TaskState {
                enabled,
                interval_minutes,
            };
            (key, state)
        });
        Ok(states.collect())
    }

    /// Writes down how a chore went.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn record_run(&self, key: &str, outcome: &Outcome) -> Result<()> {
        let record = "INSERT INTO periodic_task_runs
                (task_key, last_started_at, last_finished_at, last_status, last_detail)
            VALUES ($1, $2, $3, $4, $5)
            ON CONFLICT (task_key) DO UPDATE SET last_started_at = $2, last_finished_at = $3,
                last_status = $4, last_detail = $5";
        let record = sqlx::query(record)
            .bind(key)
            .bind(outcome.started)
            .bind(Utc::now());
        record
            .bind(outcome.status)
            .bind(&outcome.detail)
            .execute(&self.pool)
            .await?;
        Ok(())
    }
}
