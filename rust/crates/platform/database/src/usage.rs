/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 14:35:54.824290
+ Revised: 	2026/12/25 14:35:54.824290
*/

//! How often each route is called, and by whom.

use std::collections::BTreeMap;

use chrono::{DateTime, NaiveDate, Utc};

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

/// The rows, with the calls of an account deleted meanwhile given to no one. Sorted, so two
/// servers writing at once take the locks in the same order.
const ADD_CALLS: &str = "INSERT INTO endpoint_stats (method, path, user_id, count, last_at)
    SELECT method, path, users.id, sum(calls.count), max(calls.last_at)
    FROM unnest($1::text[], $2::text[], $3::int[], $4::int[], $5::timestamptz[])
        AS calls (method, path, user_id, count, last_at)
    LEFT JOIN users ON users.id = calls.user_id
    GROUP BY method, path, users.id ORDER BY method, path, users.id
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

impl Database {
    /// Adds calls to the counts, all or none.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn add_usage(&self, calls: &BTreeMap<Calls, Usage>) -> Result<()> {
        let rows = columns(calls);
        let mut work = self.begin_chore().await?;
        let add = sqlx::query(ADD_CALLS)
            .bind(rows.methods)
            .bind(rows.paths)
            .bind(&rows.users);
        add.bind(&rows.counts)
            .bind(rows.last)
            .execute(&mut *work)
            .await?;
        let add = sqlx::query(ADD_DAYS)
            .bind(&rows.users)
            .bind(rows.days)
            .bind(&rows.counts);
        add.execute(&mut *work).await?;
        Ok(work.commit().await?)
    }
}
