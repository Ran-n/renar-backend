/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:30:31.715236
+ Revised: 	2026/12/25 18:30:31.715236
*/

//! What the commands on the server's own machine read and change.

use chrono::{DateTime, Utc};

use crate::{Database, Result};

/// How many records of an address were deleted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lifted {
    /// Bans for good.
    pub bans: u64,
    /// Offences, with the temporary bans they led to.
    pub strikes: u64,
}

/// Someone in the closed test.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Tester {
    /// An account with the tester's mark: its address, its name and since when.
    Joined(String, String, DateTime<Utc>),
    /// An address that no account has proved yet, and since when it is on the list.
    Waiting(String, DateTime<Utc>),
}

impl Database {
    /// Lifts every ban of an address. The offences go too: with as many as before, the next one
    /// would be a ban for good at once. A running server remembers its bans until it restarts.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn lift_bans(&self, ip: &str) -> Result<Lifted> {
        let mut work = self.begin_chore().await?;
        let mut gone = [0; 2];
        let deletes = [
            "DELETE FROM banned_ips WHERE ip = $1",
            "DELETE FROM strikes WHERE ip = $1",
        ];
        for (count, delete) in gone.iter_mut().zip(deletes) {
            let done = sqlx::query(delete).bind(ip).execute(&mut *work).await?;
            *count = done.rows_affected();
        }
        work.commit().await?;
        let [bans, strikes] = gone;
        Ok(Lifted { bans, strikes })
    }

    /// The testers, those who joined first.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn testers(&self) -> Result<Vec<Tester>> {
        let joined = "SELECT email, username, tester_since FROM users
            WHERE tester_since IS NOT NULL ORDER BY tester_since, id";
        let joined: Vec<(String, String, _)> = sqlx::query_as(joined).fetch_all(&self.pool).await?;
        let waiting = "SELECT email, created_at FROM tester_invites ORDER BY created_at, email";
        let waiting: Vec<(String, _)> = sqlx::query_as(waiting).fetch_all(&self.pool).await?;
        let joined = joined
            .into_iter()
            .map(|(email, name, since)| Tester::Joined(email, name, since));
        let waiting = waiting
            .into_iter()
            .map(|(email, since)| Tester::Waiting(email, since));
        Ok(joined.chain(waiting).collect())
    }

    /// The numbers of every account.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn account_ids(&self) -> Result<Vec<i32>> {
        let list = sqlx::query_scalar("SELECT id FROM users ORDER BY id");
        Ok(list.fetch_all(&self.pool).await?)
    }
}
