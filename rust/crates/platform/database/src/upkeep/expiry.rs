/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:30:31.627357
+ Revised: 	2026/12/25 18:30:31.627357
*/

//! What is kept only for a time: accounts nobody confirmed or whose owner left, the names of
//! deleted ones, decisions about people, and exports.

use chrono::{DateTime, Utc};

use crate::{Database, Result, Work};

/// Why an account's time is over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Leaving {
    /// It was made before the moment, and never confirmed its address.
    NeverConfirmed(DateTime<Utc>),
    /// Its owner asked for its deletion before the moment.
    Asked(DateTime<Utc>),
}

/// The statements for one reason: listing the accounts, and holding one that still is.
macro_rules! leaving {
    ($which:literal) => {
        (
            concat!("SELECT id FROM users WHERE ", $which, " ORDER BY id"),
            concat!(
                "SELECT id FROM users WHERE ",
                $which,
                " AND id = $2 FOR UPDATE"
            ),
        )
    };
}

impl Leaving {
    const fn queries(self) -> ((&'static str, &'static str), DateTime<Utc>) {
        match self {
            Self::NeverConfirmed(before) => {
                (leaving!("NOT email_confirmed AND created_at < $1"), before)
            }
            Self::Asked(before) => (leaving!("deletion_requested_at < $1"), before),
        }
    }
}

/// An export whose time is over, by the reader's plan: a finished one since it was, a failed one
/// since it was asked for.
macro_rules! expired_export {
    () => {
        "finished AND CASE WHEN error IS NULL THEN completed_at ELSE queued_at END
            <= now() - make_interval(days => CASE WHEN premium_until > now() THEN 1 ELSE 7 END)
        AND users.id = user_id"
    };
}

impl Work {
    /// The accounts whose time is over.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn leaving_accounts(&mut self, why: Leaving) -> Result<Vec<i32>> {
        let ((list, _), before) = why.queries();
        let list = sqlx::query_scalar(list).bind(before);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    /// Holds an account until this transaction ends, if its time is still over: its owner may have
    /// confirmed the address or come back since it was listed.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn hold_leaving(&mut self, id: i32, why: Leaving) -> Result<bool> {
        let ((_, hold), before) = why.queries();
        let hold = sqlx::query_scalar::<_, i32>(hold).bind(before).bind(id);
        Ok(hold.fetch_optional(&mut *self.0).await?.is_some())
    }

    /// Whose exports are to go.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn expired_exports(&mut self) -> Result<Vec<i32>> {
        let list = concat!(
            "SELECT user_id FROM export_jobs, users WHERE ",
            expired_export!(),
            " ORDER BY user_id"
        );
        Ok(sqlx::query_scalar(list).fetch_all(&mut *self.0).await?)
    }

    /// Deletes the row of an export if it still is to go: its owner may have asked for a new one
    /// since it was listed. While this transaction lasts nobody can, so the file goes in it.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn drop_expired_export(&mut self, user: i32) -> Result<bool> {
        let delete = concat!(
            "DELETE FROM export_jobs USING users WHERE user_id = $1 AND ",
            expired_export!()
        );
        let done = sqlx::query(delete).bind(user).execute(&mut *self.0).await?;
        Ok(done.rows_affected() == 1)
    }
}

impl Database {
    /// Forgets the names of accounts deleted before a moment. How many.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn forget_released_names(&self, before: DateTime<Utc>) -> Result<u64> {
        let forget = sqlx::query("DELETE FROM released_usernames WHERE released_at < $1");
        let done = forget.bind(before).execute(&self.pool).await?;
        Ok(done.rows_affected())
    }

    /// Deletes the decisions whose measure ended before a moment. How many.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn forget_decisions(&self, before: DateTime<Utc>) -> Result<u64> {
        let forget = sqlx::query("DELETE FROM moderation_decisions WHERE measure_ended_at < $1");
        let done = forget.bind(before).execute(&self.pool).await?;
        Ok(done.rows_affected())
    }
}
