/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:44:02.044079
+ Revised: 	2026/12/25 18:44:02.044079
*/

//! How the whole site is used, for the panel.

use chrono::{DateTime, Utc};
use sqlx::FromRow;

use super::activity::{DayCount, EndpointCount};
use crate::{Result, Work};

/// The totals of the site.
#[derive(Debug, Clone, FromRow)]
pub struct SiteUsage {
    /// Requests ever made.
    pub requests: i64,
    /// Routes ever called.
    pub endpoints: i64,
    /// Sign-ins.
    pub logins: i64,
    /// Accounts.
    pub users: i64,
    /// Accounts that did something in the last day.
    pub active_today: i64,
    /// The same for the last seven.
    pub active_week: i64,
}

/// Who called a route, and how often. Nobody is whoever wasn't signed in.
#[derive(Debug, Clone, FromRow)]
pub struct Caller {
    /// The account.
    pub user_id: Option<i32>,
    /// Its name, unless it is gone.
    pub username: Option<String>,
    /// How often.
    pub count: i64,
}

impl Work {
    /// The totals of the site.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn site_usage(&mut self) -> Result<SiteUsage> {
        let count = "SELECT
            (SELECT coalesce(sum(count), 0)::bigint FROM endpoint_stats) AS requests,
            (SELECT count(*) FROM (SELECT DISTINCT method, path FROM endpoint_stats) AS routes)
                AS endpoints,
            (SELECT count(*) FROM login_events) AS logins,
            (SELECT count(*) FROM users) AS users,
            (SELECT count(*) FROM users WHERE last_active_at >= now() - interval '1 day')
                AS active_today,
            (SELECT count(*) FROM users WHERE last_active_at >= now() - interval '7 days')
                AS active_week";
        Ok(sqlx::query_as(count).fetch_one(&mut *self.0).await?)
    }

    /// The routes called most, at most so many.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn busiest_endpoints(&mut self, most: i64) -> Result<Vec<EndpointCount>> {
        let find = "SELECT method, path, sum(count)::bigint AS total FROM endpoint_stats
            GROUP BY method, path ORDER BY total DESC, path, method LIMIT $1";
        let find = sqlx::query_as(find).bind(most);
        Ok(find.fetch_all(&mut *self.0).await?)
    }

    /// The sign-ins of each day since a moment, for the days with any.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn logins_per_day(&mut self, since: DateTime<Utc>) -> Result<Vec<DayCount>> {
        let count = "SELECT (created_at AT TIME ZONE 'UTC')::date AS day, count(*)
            FROM login_events WHERE created_at >= $1 GROUP BY day";
        let count = sqlx::query_as(count).bind(since);
        Ok(count.fetch_all(&mut *self.0).await?)
    }

    /// The accounts made on each day since a moment, for the days with any.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn sign_ups_per_day(&mut self, since: DateTime<Utc>) -> Result<Vec<DayCount>> {
        let count = "SELECT (created_at AT TIME ZONE 'UTC')::date AS day, count(*)
            FROM users WHERE created_at >= $1 GROUP BY day";
        let count = sqlx::query_as(count).bind(since);
        Ok(count.fetch_all(&mut *self.0).await?)
    }

    /// Who called a route, those who did it most first.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn callers(&mut self, (method, path): (&str, &str)) -> Result<Vec<Caller>> {
        let find = "SELECT user_id, username, sum(count)::bigint AS count
            FROM endpoint_stats LEFT JOIN users ON users.id = user_id
            WHERE method = $1 AND path = $2 GROUP BY user_id, username
            ORDER BY sum(count) DESC, user_id";
        let find = sqlx::query_as(find).bind(method).bind(path);
        Ok(find.fetch_all(&mut *self.0).await?)
    }
}
