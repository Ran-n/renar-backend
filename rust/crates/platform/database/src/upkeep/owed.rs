/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/27 16:46:00.265000
+ Revised: 	2026/12/28 05:07:02.170597
*/

//! Handing out the minutes that a change of a title or its episodes adds to the accounts of those who
//! watched it, and counting totals anew.
//!
//! The change itself writes down what each account is owed (`_share_watch_minutes`), as it was at that
//! moment: an account's total and what it is owed are always right together, whatever it watches
//! meanwhile.

use crate::{Database, Result, Work};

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

/// How many accounts are counted anew in one go.
const RECOUNTED: i64 = 10;
/// Notes from when on nobody can still count with an old length: once all that began before now are done.
const SEE: &str = "UPDATE new_lengths SET until = pg_current_xact_id() WHERE title_id IN (
    SELECT title_id FROM new_lengths WHERE until IS NULL FOR UPDATE SKIP LOCKED)";
/// A number that is still to come is from another server, whose database was restored here.
const NEXT: &str = "SELECT title_id FROM new_lengths
    WHERE until <= pg_snapshot_xmin(pg_current_snapshot())
        OR until > pg_snapshot_xmax(pg_current_snapshot())
    ORDER BY title_id LIMIT 1 FOR UPDATE SKIP LOCKED";
/// The entries written since the change began are told by the transaction that wrote each.
const RACERS: [&str; 2] = [
    "INSERT INTO accounts_to_recount (user_id)
        SELECT user_id FROM media_items JOIN new_lengths USING (title_id)
        WHERE title_id = $1 AND age(media_items.xmin) <= age(since::xid) ORDER BY user_id
        ON CONFLICT DO NOTHING",
    "DELETE FROM new_lengths WHERE title_id = $1",
];

impl Database {
    /// Adds the next ones to their accounts. How many they were: none also when another server is
    /// at them.
    ///
    /// # Errors
    ///
    /// When the database fails; they are still owed then.
    pub async fn hand_out_minutes(&self) -> Result<usize> {
        let mut work = self.begin_giving_way().await?;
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

    /// Finds whoever may have marked something of a title with its old length while a new one was being
    /// written, so that [`Database::recount_noted`] counts them anew. One title at a time, once everybody
    /// who was at it then is done. Whether there was one.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn find_racers(&self) -> Result<bool> {
        let mut work = self.begin().await?;
        sqlx::query(SEE).execute(&mut *work.0).await?;
        // What it saw counts from its commit on: it is itself one of those that have to be done.
        work.commit().await?;
        let mut work = self.begin().await?;
        let next: Option<i32> = sqlx::query_scalar(NEXT)
            .fetch_optional(&mut *work.0)
            .await?;
        let Some(title) = next else {
            return Ok(false);
        };
        for statement in RACERS {
            let run = sqlx::query(statement).bind(title);
            run.execute(&mut *work.0).await?;
        }
        work.commit().await?;
        Ok(true)
    }

    /// The next account after one that [`Database::find_racers`] found. None once there are no more.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn next_to_recount(&self, after: i32) -> Result<Option<i32>> {
        let next =
            "SELECT user_id FROM accounts_to_recount WHERE user_id > $1 ORDER BY user_id LIMIT 1";
        let next = sqlx::query_scalar(next).bind(after);
        let mut work = self.begin().await?;
        Ok(next.fetch_optional(&mut *work.0).await?)
    }

    /// Counts one of them anew, unless another server did. It stays noted when that fails.
    ///
    /// # Errors
    ///
    /// When the database fails, or it gave way to a request ([`crate::Failure::gave_way`]).
    pub async fn recount_noted(&self, user: i32) -> Result<()> {
        let mut work = self.begin_giving_way().await?;
        let take = sqlx::query("DELETE FROM accounts_to_recount WHERE user_id = $1").bind(user);
        if take.execute(&mut *work.0).await?.rows_affected() > 0 {
            work.recount(user).await?;
        }
        work.commit().await
    }

    /// The number of any account, to begin at: a server that is started again and again would otherwise
    /// always count the same ones. Zero without any.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn any_account(&self) -> Result<i32> {
        let mut work = self.begin().await?;
        let any = "SELECT floor(random() * coalesce(max(id), 0))::int FROM users";
        Ok(sqlx::query_scalar(any).fetch_one(&mut *work.0).await?)
    }

    /// The next accounts to be counted anew after one, a few of them. None once there are no more.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn accounts_after(&self, after: i32) -> Result<Vec<i32>> {
        let list = "SELECT id FROM users WHERE id > $1 ORDER BY id LIMIT $2";
        let list = sqlx::query_scalar(list).bind(after).bind(RECOUNTED);
        let mut work = self.begin().await?;
        Ok(list.fetch_all(&mut *work.0).await?)
    }

    /// Counts the minutes of an account anew. A total that was wrong is written to the log: something
    /// made it so.
    ///
    /// # Errors
    ///
    /// When the database fails, or it gave way to a request ([`crate::Failure::gave_way`]).
    pub async fn recount_account(&self, user: i32) -> Result<()> {
        let mut work = self.begin_giving_way().await?;
        if work.recount(user).await? {
            tracing::warn!("the watch time of account id={user} was wrong and is counted anew");
        }
        work.commit().await
    }
}

impl Work {
    /// Whether an account's total was another than its library adds up to.
    async fn recount(&mut self, user: i32) -> Result<bool> {
        let recount = sqlx::query_scalar("SELECT _recount_watch_minutes($1)").bind(user);
        Ok(recount.fetch_one(&mut *self.0).await?)
    }
}
