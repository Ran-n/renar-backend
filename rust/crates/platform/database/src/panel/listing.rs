/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:01:51.316607
+ Revised: 	2026/12/28 00:57:57.724461
*/

//! Every account, for the panel's list of them.

use chrono::{DateTime, Utc};
use sqlx::FromRow;

use crate::{Result, Work};

/// An account in the list.
#[derive(Debug, Clone, FromRow)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "they are the table's own columns"
)]
pub struct ListedUser {
    /// Its id.
    pub id: i32,
    /// Its name.
    pub username: String,
    /// Its address.
    pub email: String,
    /// Whether the address was confirmed.
    pub email_confirmed: bool,
    /// Whether it counts as confirmed without a code.
    pub email_confirmation_bypassed: bool,
    /// Whether it is suspended.
    pub banned: bool,
    /// Whether it is verified.
    pub verified: bool,
    /// Whether it asked to be.
    pub verification_requested: bool,
    /// Until when it is premium.
    pub premium_until: Option<DateTime<Utc>>,
    /// Since when it is a tester's.
    pub tester_since: Option<DateTime<Utc>>,
    /// The hash of its picture.
    pub avatar_hash: Option<String>,
    /// When it was made.
    pub created_at: DateTime<Utc>,
    /// When it was last used.
    pub last_active_at: Option<DateTime<Utc>>,
    /// Its role in the panel.
    pub role: Option<String>,
    /// The titles in its library.
    pub items: i64,
    /// Its comments.
    pub comments: i64,
    /// How often it signed in.
    pub logins: i64,
    /// When it last did.
    pub last_login: Option<DateTime<Utc>>,
    /// The requests it made.
    pub requests: i64,
}

/// The numbers above the list.
#[derive(Debug, Clone, FromRow)]
pub struct SiteTotals {
    /// Accounts.
    pub users: i64,
    /// Titles in libraries.
    pub items: i64,
    /// Episodes watched.
    pub watches: i64,
    /// Comments whose author is still there.
    pub comments: i64,
    /// Accounts used in the last day.
    pub active_today: i64,
    /// Accounts used in the last week.
    pub active_week: i64,
    /// Accounts whose home screen has its large picture.
    pub home_hero_on: i64,
    /// Accounts whose app opens on the home screen.
    pub home_on_launch_on: i64,
    /// Accounts whose address counts as confirmed without a code.
    pub bypassed_confirmation: i64,
    /// Whether they were counted from a part of the rows, so that they are only about right.
    pub is_estimate: bool,
}

impl Work {
    /// A page of the accounts, by name.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn list_users(&mut self, (limit, offset): (i64, i64)) -> Result<Vec<ListedUser>> {
        let list = "SELECT u.id, u.username, u.email, u.email_confirmed,
                u.email_confirmation_bypassed, u.banned, u.verified, u.verification_requested,
                u.premium_until, u.tester_since, i.hash AS avatar_hash, u.created_at,
                u.last_active_at, a.role,
                (SELECT count(*) FROM media_items WHERE user_id = u.id) AS items,
                (SELECT count(*) FROM comments WHERE user_id = u.id) AS comments,
                (SELECT count(*) FROM login_events WHERE user_id = u.id) AS logins,
                (SELECT max(created_at) FROM login_events WHERE user_id = u.id) AS last_login,
                (SELECT coalesce(sum(count), 0)::bigint FROM request_days WHERE user_id = u.id)
                    AS requests
            FROM (SELECT * FROM users ORDER BY username
                LIMIT $1 OFFSET $2::bigint::integer) u
            LEFT JOIN images i ON i.id = u.avatar_id
            LEFT JOIN admin_accounts a ON a.user_id = u.id";
        let list = sqlx::query_as(list).bind(limit).bind(offset);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    /// The numbers above the list. Of large tables a part is read, and they are about right.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn site_totals(&mut self) -> Result<SiteTotals> {
        let tables = ["users", "media_items", "episode_watches", "comments"];
        let shares = self.shares(&tables).await?;
        let count = "SELECT (count(*) * 100 / $1)::bigint AS users,
                (SELECT (count(*) * 100 / $2)::bigint FROM media_items TABLESAMPLE SYSTEM ($2)) AS items,
                (SELECT (count(*) * 100 / $3)::bigint FROM episode_watches TABLESAMPLE SYSTEM ($3))
                    AS watches,
                (SELECT (count(user_id) * 100 / $4)::bigint FROM comments TABLESAMPLE SYSTEM ($4))
                    AS comments,
                (count(*) FILTER (WHERE last_active_at >= now() - interval '1 day')
                    * 100 / $1)::bigint AS active_today,
                (count(*) FILTER (WHERE last_active_at >= now() - interval '7 days')
                    * 100 / $1)::bigint AS active_week,
                (count(*) FILTER (WHERE home_hero_enabled) * 100 / $1)::bigint AS home_hero_on,
                (count(*) FILTER (WHERE home_on_launch) * 100 / $1)::bigint AS home_on_launch_on,
                (count(*) FILTER (WHERE email_confirmation_bypassed) * 100 / $1)::bigint
                    AS bypassed_confirmation,
                $5 AS is_estimate
            FROM users TABLESAMPLE SYSTEM ($1)";
        let mut totals = sqlx::query_as(count);
        for table in 0..tables.len() {
            totals = totals.bind(shares.of(table));
        }
        let totals = totals.bind(shares.is_partial());
        Ok(totals.fetch_one(&mut *self.0).await?)
    }
}
