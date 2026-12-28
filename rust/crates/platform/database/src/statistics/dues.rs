/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/27 16:45:59.522225
+ Revised: 	2026/12/28 00:58:18.671962
*/

//! Whose badges have to be looked at, and what was looked at last.
//!
//! The database itself writes down who is due, in the transaction of the watch (triggers of
//! `0006_badge_dues.sql`), and when a catalogue changed something that badges depend on.

use chrono::{DateTime, Utc};
use sqlx::FromRow;

use crate::{Database, Result, Work};

/// What of an account is new since its badges were worked out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Due {
    /// The watches from this event on.
    Since(i64),
    /// Something was taken away or changed: all of it has to be looked at.
    Everything,
}

/// The last time an account's badges were worked out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, FromRow)]
pub struct Evaluation {
    /// When.
    pub evaluated_at: DateTime<Utc>,
    /// From when on time alone changes what its whole history earns.
    pub whole_from: DateTime<Utc>,
}

/// A title may have changed in a transaction that began a while before it could be seen. Looking at
/// a history once more changes nothing.
///
/// It starts from the few titles that changed lately and asks of each whether the account has it. As
/// a join, the database could read the whole library instead.
const FACTS: &str = "SELECT EXISTS (SELECT FROM title_fact_changes AS changed
    WHERE changed_at >= $2 - interval '15 minutes'
    AND (SELECT true FROM media_items
        WHERE user_id = $1 AND title_id = changed.title_id LIMIT 1))";
const SAVE: &str = "INSERT INTO badge_evaluations (user_id, evaluated_at, whole_from)
    VALUES ($1, now(), $2)
    ON CONFLICT (user_id) DO UPDATE SET evaluated_at = excluded.evaluated_at,
        whole_from = excluded.whole_from";

impl Work {
    /// What of an account waits to be looked at, held until the transaction ends. None also while a
    /// change of it isn't committed yet: whoever makes that one asks again. Waiting for it would
    /// block both, since that change may be waiting for the account.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn badge_due(&mut self, user: i32) -> Result<Option<Due>> {
        let find = "SELECT first_event FROM badge_dues WHERE user_id = $1 FOR UPDATE SKIP LOCKED";
        let find = sqlx::query_scalar(find).bind(user);
        let found: Option<Option<i64>> = find.fetch_optional(&mut *self.0).await?;
        Ok(found.map(|event| event.map_or(Due::Everything, Due::Since)))
    }

    /// Notes that an account's badges are worked out from all that this transaction found, and when
    /// they need its whole history next. What was due is done with.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn save_evaluation(&mut self, user: i32, whole_from: DateTime<Utc>) -> Result<()> {
        let save = sqlx::query(SAVE).bind(user).bind(whole_from);
        save.execute(&mut *self.0).await?;
        Ok(())
    }

    /// Forgets what [`Work::badge_due`] gave.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn settle_badge_due(&mut self, user: i32) -> Result<()> {
        let settle = sqlx::query("DELETE FROM badge_dues WHERE user_id = $1").bind(user);
        settle.execute(&mut *self.0).await?;
        Ok(())
    }

    /// The last time an account's badges were worked out, if they ever were.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn last_evaluation(&mut self, user: i32) -> Result<Option<Evaluation>> {
        let find = "SELECT evaluated_at, whole_from FROM badge_evaluations WHERE user_id = $1";
        let find = sqlx::query_as(find).bind(user);
        Ok(find.fetch_optional(&mut *self.0).await?)
    }

    /// Whether a catalogue changed something that badges depend on, of a title an account has, since
    /// a moment.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn has_changed_titles(&mut self, user: i32, since: DateTime<Utc>) -> Result<bool> {
        let find = sqlx::query_scalar(FACTS).bind(user).bind(since);
        Ok(find.fetch_one(&mut *self.0).await?)
    }
}

impl Database {
    /// The accounts whose badges have waited since before a moment, the longest first, at most so
    /// many.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn overdue_badges(&self, before: DateTime<Utc>, most: i64) -> Result<Vec<i32>> {
        let mut work = self.begin().await?;
        let list = "SELECT user_id FROM badge_dues WHERE since < $1 ORDER BY since LIMIT $2";
        let list = sqlx::query_scalar(list).bind(before).bind(most);
        Ok(list.fetch_all(&mut *work.0).await?)
    }
}
