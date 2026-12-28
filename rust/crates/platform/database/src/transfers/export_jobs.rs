/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:34:01.732959
+ Revised: 	2026/12/28 06:30:08.411521
*/

//! The export each account asked for last. Its file is on the disk.

use chrono::{DateTime, Utc};
use sqlx::FromRow;

use crate::{Result, Work};

/// An export that was asked for.
#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct ExportJob {
    /// Whose it is.
    pub user_id: i32,
    /// When it was asked for.
    pub queued_at: DateTime<Utc>,
    /// Whether it ended.
    pub finished: bool,
    /// Why it failed.
    pub error: Option<String>,
    /// When its file was ready.
    pub completed_at: Option<DateTime<Utc>>,
}

const FIND: &str = "SELECT user_id, queued_at, finished, error, completed_at FROM export_jobs
    WHERE user_id = $1";
const HOLD: &str = "SELECT user_id, queued_at, finished, error, completed_at FROM export_jobs
    WHERE user_id = $1 FOR UPDATE";

impl Work {
    /// The export an account asked for last.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn export_job(&mut self, user: i32) -> Result<Option<ExportJob>> {
        let find = sqlx::query_as(FIND).bind(user);
        Ok(find.fetch_optional(&mut *self.0).await?)
    }

    /// The same, and nobody else changes it until this transaction ends.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn hold_export_job(&mut self, user: i32) -> Result<Option<ExportJob>> {
        let hold = sqlx::query_as(HOLD).bind(user);
        Ok(hold.fetch_optional(&mut *self.0).await?)
    }

    /// Writes down that an account asks for its first export. False when another request did at
    /// the same moment.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn add_export_job(&mut self, user: i32) -> Result<bool> {
        let add = "INSERT INTO export_jobs (user_id, queued_at, finished) VALUES ($1, $2, false)
            ON CONFLICT (user_id) DO NOTHING";
        let add = sqlx::query(add).bind(user).bind(Utc::now());
        Ok(add.execute(&mut *self.0).await?.rows_affected() > 0)
    }

    /// Writes down that an account asks for another export.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn queue_export_again(&mut self, user: i32) -> Result<()> {
        let queue = "UPDATE export_jobs SET queued_at = $2, finished = false, error = NULL,
            completed_at = NULL WHERE user_id = $1";
        let queue = sqlx::query(queue).bind(user).bind(Utc::now());
        queue.execute(&mut *self.0).await?;
        Ok(())
    }

    /// Writes down that an export ended, with why if it failed. False when nobody waits for it any
    /// more: the account is gone.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn finish_export_job(&mut self, user: i32, error: Option<&str>) -> Result<bool> {
        let finish = "UPDATE export_jobs SET finished = true, error = $2,
            completed_at = CASE WHEN $2 IS NULL THEN $3 END WHERE user_id = $1";
        let finish = sqlx::query(finish).bind(user).bind(error).bind(Utc::now());
        Ok(finish.execute(&mut *self.0).await?.rows_affected() > 0)
    }

    /// Forgets an export.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn delete_export_job(&mut self, user: i32) -> Result<()> {
        let delete = sqlx::query("DELETE FROM export_jobs WHERE user_id = $1").bind(user);
        delete.execute(&mut *self.0).await?;
        Ok(())
    }

    /// Those of the accounts that have no export, among them any that is gone.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn without_export_job(&mut self, users: &[i32]) -> Result<Vec<i32>> {
        let find = "SELECT id FROM unnest($1::integer[]) AS given (id)
            WHERE NOT EXISTS (SELECT FROM export_jobs WHERE user_id = given.id)";
        let find = sqlx::query_scalar(find).bind(users);
        Ok(find.fetch_all(&mut *self.0).await?)
    }

    /// The accounts whose export ended, well or not, before a moment.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn exports_ended_before(&mut self, moment: DateTime<Utc>) -> Result<Vec<i32>> {
        let list = "SELECT user_id FROM export_jobs WHERE finished
            AND (completed_at < $1 OR (error IS NOT NULL AND queued_at < $1)) ORDER BY user_id";
        let list = sqlx::query_scalar(list).bind(moment);
        Ok(list.fetch_all(&mut *self.0).await?)
    }
}
