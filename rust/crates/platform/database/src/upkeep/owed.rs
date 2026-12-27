/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/27 16:46:00.265000
+ Revised: 	2026/12/27 18:04:53.207178
*/

//! Handing out the minutes that a change of a title or its episodes adds to many accounts.
//!
//! The change itself writes down what each account is owed (`_share_watch_minutes`), as it was at that
//! moment: an account's total and what it is owed are always right together, whatever it watches
//! meanwhile.

use crate::{Database, Result};

/// How many are taken at once. Their accounts are held until the batch is kept, a fifth of a second.
const AT_ONCE: i64 = 250;
/// One server hands them out at a time: two would wait for each other's accounts.
const TURN: &str = "SELECT pg_try_advisory_xact_lock(
    hashtextextended('owed_watch_minutes ' || current_schema()::text, 0))";
const TAKE: &str = "WITH taken AS (
        DELETE FROM owed_watch_minutes
        WHERE id IN (SELECT id FROM owed_watch_minutes ORDER BY id LIMIT $1)
        RETURNING user_id, minutes)
    SELECT coalesce(array_agg(user_id), '{}'), coalesce(array_agg(minutes), '{}') FROM taken";

impl Database {
    /// Adds the next ones to their accounts. How many they were: none also when another server is
    /// at them.
    ///
    /// # Errors
    ///
    /// When the database fails; they are still owed then.
    pub async fn hand_out_minutes(&self) -> Result<usize> {
        let mut work = self.begin().await?;
        let is_ours: bool = sqlx::query_scalar(TURN).fetch_one(&mut *work.0).await?;
        if !is_ours {
            return Ok(0);
        }
        let taken = sqlx::query_as(TAKE).bind(AT_ONCE);
        let (users, minutes): (Vec<i32>, Vec<i64>) = taken.fetch_one(&mut *work.0).await?;
        if !users.is_empty() {
            let add = sqlx::query("SELECT _add_watch_minutes($1, $2)");
            let add = add.bind(&users).bind(&minutes);
            add.execute(&mut *work.0).await?;
            work.commit().await?;
        }
        Ok(users.len())
    }
}
