/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:30:31.627357
+ Revised: 	2026/12/25 20:16:44.482246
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
