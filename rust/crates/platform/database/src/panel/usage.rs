/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:44:02.044079
+ Revised: 	2026/12/28 00:58:03.897235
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
    /// Sign-ins of the last 400 days: older ones are forgotten.
    pub logins: i64,
    /// Accounts.
    pub users: i64,
    /// Accounts that did something in the last day.
    pub active_today: i64,
    /// The same for the last seven.
    pub active_week: i64,
    /// Whether the last four were counted from a part of the rows, so that they are only about right.
    pub is_estimate: bool,
}

/// How often a route was called, and by how many.
#[derive(Debug, Clone, Copy, Default, FromRow)]
pub struct RouteUsage {
    /// How often.
    pub count: i64,
    /// By how many accounts. Everyone who wasn't signed in is one.
    pub callers: i64,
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
    /// The totals of the site. Of large tables a part is read, and what comes from them is about right.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn site_usage(&mut self) -> Result<SiteUsage> {
        let shares = self.shares(&["users", "login_events"]).await?;
        let count = "SELECT
            (SELECT coalesce(sum(count), 0)::bigint FROM endpoint_totals) AS requests,
            (SELECT count(*) FROM endpoint_totals) AS endpoints,
            (SELECT (count(*) * 100 / $2)::bigint FROM login_events TABLESAMPLE SYSTEM ($2)) AS logins,
            (count(*) * 100 / $1)::bigint AS users,
            (count(*) FILTER (WHERE last_active_at >= now() - interval '1 day') * 100 / $1)::bigint
                AS active_today,
            (count(*) FILTER (WHERE last_active_at >= now() - interval '7 days') * 100 / $1)::bigint
                AS active_week,
            $3 AS is_estimate
            FROM users TABLESAMPLE SYSTEM ($1)";
        let count = sqlx::query_as(count).bind(shares.of(0)).bind(shares.of(1));
        let count = count.bind(shares.is_partial());
        Ok(count.fetch_one(&mut *self.0).await?)
    }

    /// The routes called most, at most so many.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn busiest_endpoints(&mut self, most: i64) -> Result<Vec<EndpointCount>> {
        let find = "SELECT method, path, count FROM endpoint_totals
            ORDER BY count DESC, path, method LIMIT $1";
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

    /// How often a route was called, and by how many.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn route_usage(&mut self, (method, path): (&str, &str)) -> Result<RouteUsage> {
        let find = "SELECT count, callers FROM endpoint_totals WHERE method = $1 AND path = $2";
        let find = sqlx::query_as(find).bind(method).bind(path);
        let found: Option<RouteUsage> = find.fetch_optional(&mut *self.0).await?;
        Ok(found.unwrap_or_default())
    }

    /// Who called a route, those who did it most first, at most so many.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn callers(
        &mut self,
        (method, path): (&str, &str),
        most: i64,
    ) -> Result<Vec<Caller>> {
        let find = "SELECT user_id, username, count FROM (
                SELECT user_id, count FROM endpoint_stats WHERE method = $1 AND path = $2
                ORDER BY count DESC, user_id LIMIT $3) AS most
            LEFT JOIN users ON users.id = user_id ORDER BY count DESC, user_id";
        let find = sqlx::query_as(find).bind(method).bind(path).bind(most);
        Ok(find.fetch_all(&mut *self.0).await?)
    }
}
