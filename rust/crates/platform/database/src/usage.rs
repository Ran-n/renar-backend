/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:54.824290
+ Revised: 	2026/12/28 00:59:01.366886
*/

//! How often each route is called, and by whom.

use std::collections::{BTreeMap, HashSet};

use chrono::{DateTime, NaiveDate, Utc};
use sqlx::PgConnection;

use crate::{Database, Result};

/// One route called by one account on one day.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Calls {
    /// `GET`, `POST`…
    pub method: String,
    /// The route's template, `/media/{item_id}`, never the path asked for.
    pub path: &'static str,
    /// Who called, if signed in.
    pub user_id: Option<i32>,
    /// The day, UTC.
    pub day: NaiveDate,
}

/// How many calls, and when the last was.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Usage {
    /// How many.
    pub count: i32,
    /// The last one.
    pub last_at: DateTime<Utc>,
}

impl Usage {
    /// Both together.
    #[must_use]
    pub fn and(self, other: Self) -> Self {
        let count = self.count.saturating_add(other.count);
        Self {
            count,
            last_at: self.last_at.max(other.last_at),
        }
    }
}

/// Each column of the rows to write: many rows go in one statement.
#[derive(Default)]
struct Columns {
    methods: Vec<String>,
    paths: Vec<&'static str>,
    users: Vec<Option<i32>>,
    days: Vec<NaiveDate>,
    counts: Vec<i32>,
    last: Vec<DateTime<Utc>>,
}

fn columns(calls: &BTreeMap<Calls, Usage>) -> Columns {
    let mut columns = Columns::default();
    for (call, usage) in calls {
        columns.methods.push(call.method.clone());
        columns.paths.push(call.path);
        columns.users.push(call.user_id);
        columns.days.push(call.day);
        columns.counts.push(usage.count);
        columns.last.push(usage.last_at);
    }
    columns
}

/// Holds the accounts that called, by number, so that none goes away meanwhile. Whoever deletes one
/// holds it first too.
const HOLD: &str = "SELECT id FROM users WHERE id = ANY($1) ORDER BY id FOR KEY SHARE";
/// Then the totals of the routes: writing the counts adds to them (`0013_what_was_done`).
const HOLD_TOTALS: &str = "SELECT FROM endpoint_totals
    WHERE (method, path) IN (SELECT * FROM unnest($1::text[], $2::text[]))
    ORDER BY method, path FOR NO KEY UPDATE";
/// What each account called, and with no account what nobody did: they weren't signed in, or their
/// account was deleted meanwhile. Sorted, as all of these are, so two servers writing at once take
/// the locks in the same order.
const ADD_CALLS: &str = "INSERT INTO endpoint_stats (method, path, user_id, count, last_at)
    SELECT method, path, user_id, sum(calls.count), max(calls.last_at)
    FROM unnest($1::text[], $2::text[], $3::int[], $4::int[], $5::timestamptz[])
        AS calls (method, path, user_id, count, last_at)
    GROUP BY method, path, user_id ORDER BY method, path, user_id
    ON CONFLICT ON CONSTRAINT uq_endpoint_stat DO UPDATE SET
        count = endpoint_stats.count + excluded.count,
        last_at = greatest(endpoint_stats.last_at, excluded.last_at)";
const ADD_DAYS: &str = "INSERT INTO request_days (user_id, day, count)
    SELECT user_id, day, sum(calls.count)
    FROM unnest($1::int[], $2::date[], $3::int[]) AS calls (user_id, day, count)
    WHERE user_id IS NOT NULL GROUP BY user_id, day ORDER BY user_id, day
    ON CONFLICT ON CONSTRAINT uq_request_day DO UPDATE SET
        count = request_days.count + excluded.count";

impl Columns {
    /// Leaves out the accounts that aren't among these.
    fn only(&mut self, there: &HashSet<i32>) {
        for user in &mut self.users {
            *user = user.filter(|user| there.contains(user));
        }
    }

    async fn add_calls(&self, work: &mut PgConnection) -> Result<()> {
        let hold = sqlx::query(HOLD_TOTALS)
            .bind(&self.methods)
            .bind(&self.paths);
        hold.execute(&mut *work).await?;
        let add = sqlx::query(ADD_CALLS).bind(&self.methods).bind(&self.paths);
        let add = add.bind(&self.users).bind(&self.counts).bind(&self.last);
        add.execute(work).await?;
        Ok(())
    }

    async fn add_days(&self, work: &mut PgConnection) -> Result<()> {
        let add = sqlx::query(ADD_DAYS).bind(&self.users);
        let add = add.bind(&self.days).bind(&self.counts);
        add.execute(work).await?;
        Ok(())
    }
}

impl Database {
    /// Adds calls to the counts, all or none.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn add_usage(&self, calls: &BTreeMap<Calls, Usage>) -> Result<()> {
        let mut rows = columns(calls);
        let mut work = self.begin_chore().await?;
        let there = sqlx::query_scalar(HOLD).bind(&rows.users);
        let there: Vec<i32> = there.fetch_all(&mut *work).await?;
        rows.only(&there.into_iter().collect());
        rows.add_days(&mut work).await?;
        // Every server adds to the same few totals, so they come last and are held only until the
        // commit.
        rows.add_calls(&mut work).await?;
        Ok(work.commit().await?)
    }
}
