/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:30:31.715236
+ Revised: 	2026/12/25 20:06:21.882082
*/

//! What the commands on the server's own machine read and change.

use chrono::{DateTime, Utc};
use sqlx::FromRow;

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

/// What adding an address to the testers' list did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Invited {
    /// No account has proved it yet.
    Waiting,
    /// Its account has the tester's perks since now.
    Granted,
    /// Its account had them before.
    Already,
}

/// An account with how much it holds.
#[derive(Debug, Clone, FromRow)]
pub struct AccountRow {
    /// Its number.
    pub id: i32,
    /// Its name.
    pub username: String,
    /// When it was made.
    pub created_at: DateTime<Utc>,
    /// When it was last used.
    pub last_active_at: Option<DateTime<Utc>>,
    /// The titles in its library.
    pub titles: i64,
    /// Its reviews.
    pub reviews: i64,
    /// Its comments.
    pub comments: i64,
    /// Its lists.
    pub lists: i64,
    /// How often it signed in.
    pub logins: i64,
    /// Its role in the panel.
    pub role: Option<String>,
    /// Whether its address was confirmed.
    pub email_confirmed: bool,
    /// Whether it is suspended.
    pub banned: bool,
    /// Whether it asked to be deleted.
    pub is_leaving: bool,
}

impl AccountRow {
    /// Whether it holds nothing and has no role, so nobody would miss it.
    #[must_use]
    pub fn is_unused(&self) -> bool {
        self.role.is_none() && self.titles + self.reviews + self.comments + self.lists == 0
    }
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

    /// Puts an address, in its stored form, on the testers' list, or gives the perks at once to the
    /// account that proved it. One that counts as confirmed without a code proved nothing.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn invite_tester(&self, email: &str) -> Result<Invited> {
        let mut work = self.begin().await?;
        let add = "INSERT INTO tester_invites (email, created_at) VALUES ($1, $2)
            ON CONFLICT DO NOTHING";
        let add = sqlx::query(add).bind(email).bind(Utc::now());
        add.execute(&mut *work.0).await?;
        // The list first and then the account, held: an address confirmed at the same moment is
        // either seen here or sees the list.
        let find = "SELECT id, tester_since IS NOT NULL FROM users WHERE email = $1
                AND email_confirmed AND NOT email_confirmation_bypassed";
        let lock = "SELECT id FROM users WHERE email = $1 FOR UPDATE";
        sqlx::query(lock).bind(email).execute(&mut *work.0).await?;
        let find = sqlx::query_as::<_, (i32, bool)>(find).bind(email);
        let found = find.fetch_optional(&mut *work.0).await?;
        if let Some((id, _)) = found {
            work.claim_tester_perks(id).await?;
        }
        work.commit().await?;
        Ok(match found {
            None => Invited::Waiting,
            Some((_, false)) => Invited::Granted,
            Some((_, true)) => Invited::Already,
        })
    }

    /// Takes an address, in its stored form, off the testers' list and the mark off its account,
    /// which keeps its premium. False when there was neither.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn withdraw_tester(&self, email: &str) -> Result<bool> {
        let mut work = self.begin().await?;
        let mut changed = 0;
        for statement in [
            "DELETE FROM tester_invites WHERE email = $1",
            "UPDATE users SET tester_since = NULL WHERE email = $1 AND tester_since IS NOT NULL",
        ] {
            let done = sqlx::query(statement).bind(email);
            changed += done.execute(&mut *work.0).await?.rows_affected();
        }
        work.commit().await?;
        Ok(changed > 0)
    }

    /// Every account with how much it holds, by number.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn accounts_held(&self) -> Result<Vec<AccountRow>> {
        // Each table is counted once, not once per account.
        let list = "WITH titles AS (SELECT user_id, count(*) FROM media_items GROUP BY user_id),
                written AS (SELECT user_id, count(*) FROM reviews GROUP BY user_id),
                said AS (SELECT user_id, count(*) FROM comments GROUP BY user_id),
                kept AS (SELECT user_id, count(*) FROM lists GROUP BY user_id),
                entered AS (SELECT user_id, count(*) FROM login_events GROUP BY user_id)
            SELECT u.id, u.username, u.created_at, u.last_active_at, a.role, u.email_confirmed,
                u.banned, u.deletion_requested_at IS NOT NULL AS is_leaving,
                coalesce(titles.count, 0) AS titles, coalesce(written.count, 0) AS reviews,
                coalesce(said.count, 0) AS comments, coalesce(kept.count, 0) AS lists,
                coalesce(entered.count, 0) AS logins
            FROM users u
            LEFT JOIN admin_accounts a ON a.user_id = u.id
            LEFT JOIN titles ON titles.user_id = u.id
            LEFT JOIN written ON written.user_id = u.id
            LEFT JOIN said ON said.user_id = u.id
            LEFT JOIN kept ON kept.user_id = u.id
            LEFT JOIN entered ON entered.user_id = u.id
            ORDER BY u.id";
        Ok(sqlx::query_as(list).fetch_all(&self.pool).await?)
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
