/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:54.824290
+ Revised: 	2026/12/27 18:04:53.286405
*/

//! How often each route is called, and by whom.

use std::collections::BTreeMap;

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

/// What each account called. Sorted, as all of these are, so two servers writing at once take the
/// locks in the same order.
const ADD_CALLS: &str = "INSERT INTO endpoint_stats (method, path, user_id, count, last_at)
    SELECT method, path, users.id, sum(calls.count), max(calls.last_at)
    FROM unnest($1::text[], $2::text[], $3::int[], $4::int[], $5::timestamptz[])
        AS calls (method, path, user_id, count, last_at)
    JOIN users ON users.id = calls.user_id
    GROUP BY method, path, users.id ORDER BY method, path, users.id
    ON CONFLICT ON CONSTRAINT uq_endpoint_stat DO UPDATE SET
        count = endpoint_stats.count + excluded.count,
        last_at = greatest(endpoint_stats.last_at, excluded.last_at)";
/// The calls of no one: nobody was signed in, or their account was deleted meanwhile. Every server
/// adds to the same few rows, so they come last and are held only until the commit.
const ADD_NOBODYS: &str = "INSERT INTO endpoint_stats (method, path, user_id, count, last_at)
    SELECT method, path, NULL, sum(calls.count), max(calls.last_at)
    FROM unnest($1::text[], $2::text[], $3::int[], $4::int[], $5::timestamptz[])
        AS calls (method, path, user_id, count, last_at)
    WHERE NOT EXISTS (SELECT FROM users WHERE users.id = calls.user_id)
    GROUP BY method, path ORDER BY method, path
    ON CONFLICT ON CONSTRAINT uq_endpoint_stat DO UPDATE SET
        count = endpoint_stats.count + excluded.count,
        last_at = greatest(endpoint_stats.last_at, excluded.last_at)";
const ADD_DAYS: &str = "INSERT INTO request_days (user_id, day, count)
    SELECT users.id, day, sum(calls.count)
    FROM unnest($1::int[], $2::date[], $3::int[]) AS calls (user_id, day, count)
    JOIN users ON users.id = calls.user_id
    GROUP BY users.id, day ORDER BY users.id, day
    ON CONFLICT ON CONSTRAINT uq_request_day DO UPDATE SET
        count = request_days.count + excluded.count";

impl Columns {
    async fn add_calls(&self, work: &mut PgConnection, statement: &'static str) -> Result<()> {
        let add = sqlx::query(statement).bind(&self.methods).bind(&self.paths);
        let add = add.bind(&self.users).bind(&self.counts).bind(&self.last);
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
        let rows = columns(calls);
        let mut work = self.begin_chore().await?;
        rows.add_calls(&mut work, ADD_CALLS).await?;
        let add = sqlx::query(ADD_DAYS).bind(&rows.users);
        let add = add.bind(&rows.days).bind(&rows.counts);
        add.execute(&mut *work).await?;
        rows.add_calls(&mut work, ADD_NOBODYS).await?;
        Ok(work.commit().await?)
    }
}
