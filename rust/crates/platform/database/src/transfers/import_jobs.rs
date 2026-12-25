/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:34:01.870976
+ Revised: 	2026/12/25 19:45:14.144968
*/

//! How the last import of each kind went, for a server that was started since.

use chrono::Utc;
use serde_json::Value;
use sqlx::FromRow;

use crate::{Result, Work};

/// The state of an import that ran, or was running when the server stopped.
#[derive(Debug, Clone, PartialEq, FromRow)]
pub struct ImportJob {
    /// Where the file was from: `renar` or `tvtime`.
    pub kind: String,
    /// Whether it ended.
    pub finished: bool,
    /// Why it failed.
    pub error: Option<String>,
    /// What it did.
    pub summary: Option<Value>,
}

impl Work {
    /// Writes down how an account's import stands, in the place of the last one of its kind.
    ///
    /// # Errors
    ///
    /// When the database fails, or the account is gone; so do all of this file.
    pub async fn save_import_job(&mut self, user: i32, job: &ImportJob) -> Result<()> {
        let save = "INSERT INTO import_jobs (user_id, kind, finished, error, summary, updated_at)
            VALUES ($1, $2, $3, $4, $5, $6)
            ON CONFLICT (user_id, kind) DO UPDATE SET finished = excluded.finished,
                error = excluded.error, summary = excluded.summary,
                updated_at = excluded.updated_at";
        let save = sqlx::query(save).bind(user).bind(&job.kind);
        let save = save.bind(job.finished).bind(&job.error).bind(&job.summary);
        save.bind(Utc::now()).execute(&mut *self.0).await?;
        Ok(())
    }

    /// An account's last import, whatever its kind.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn last_import(&mut self, user: i32) -> Result<Option<ImportJob>> {
        let find = "SELECT kind, finished, error, summary FROM import_jobs WHERE user_id = $1
            ORDER BY updated_at DESC LIMIT 1";
        let find = sqlx::query_as(find).bind(user);
        Ok(find.fetch_optional(&mut *self.0).await?)
    }
}
