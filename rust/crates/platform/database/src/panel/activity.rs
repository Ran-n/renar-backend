/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:01:51.133558
+ Revised: 	2026/12/25 18:54:10.486773
*/

//! What an account did, for its page in the panel.

use chrono::{DateTime, NaiveDate, Utc};
use sqlx::FromRow;

use crate::{Result, Work};

/// The totals of an account.
#[derive(Debug, Clone, FromRow)]
pub struct Activity {
    /// How often it signed in.
    pub logins: i64,
    /// When it last did.
    pub last_login: Option<DateTime<Utc>>,
    /// The titles in its library.
    pub library_items: i64,
    /// Those it marked as favourites.
    pub favorites: i64,
    /// Its comments.
    pub comments: i64,
    /// The episodes it watched.
    pub episodes_watched: i64,
    /// The requests it made.
    pub requests: i64,
}

/// What a day's count is of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Moments {
    /// Requests.
    Requests,
    /// Sign-ins.
    Logins,
    /// Films and episodes watched.
    Watches,
    /// Comments written.
    Comments,
    /// Titles added to the library.
    Added,
}

/// A day and how much happened on it.
pub type DayCount = (NaiveDate, i64);
/// A route, by its method and path, and how often it was called.
pub type EndpointCount = (String, String, i64);

/// A title in someone's library.
#[derive(Debug, Clone, FromRow)]
pub struct LibraryRow {
    /// What it is called.
    pub title: String,
    /// The year it came out.
    pub year: Option<i32>,
    /// What it is.
    pub media_type: String,
    /// How far they are with it.
    pub status: String,
    /// What they gave it.
    pub rating: Option<i32>,
}

impl Work {
    /// The totals of an account.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn activity(&mut self, id: i32) -> Result<Activity> {
        let count = "SELECT
            (SELECT count(*) FROM login_events WHERE user_id = $1) AS logins,
            (SELECT max(created_at) FROM login_events WHERE user_id = $1) AS last_login,
            (SELECT count(*) FROM media_items WHERE user_id = $1) AS library_items,
            (SELECT count(*) FROM media_items WHERE user_id = $1 AND is_favorite) AS favorites,
            (SELECT count(*) FROM comments WHERE user_id = $1) AS comments,
            (SELECT count(*) FROM episode_watches JOIN media_items m ON m.id = media_item_id
                WHERE m.user_id = $1) AS episodes_watched,
            (SELECT coalesce(sum(count), 0)::bigint FROM request_days WHERE user_id = $1)
                AS requests";
        let count = sqlx::query_as(count).bind(id);
        Ok(count.fetch_one(&mut *self.0).await?)
    }

    /// How much of something there was on each day since a moment, for the days with any.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn per_day(
        &mut self,
        id: i32,
        (what, since): (Moments, DateTime<Utc>),
    ) -> Result<Vec<DayCount>> {
        let count = match what {
            Moments::Requests => {
                "SELECT day, count::bigint FROM request_days
                    WHERE user_id = $1 AND day >= ($2 AT TIME ZONE 'UTC')::date"
            }
            Moments::Logins => {
                "SELECT (created_at AT TIME ZONE 'UTC')::date AS day, count(*) FROM login_events
                    WHERE user_id = $1 AND created_at >= $2 GROUP BY day"
            }
            Moments::Watches => {
                "SELECT (watched_at AT TIME ZONE 'UTC')::date AS day, count(*) FROM watch_events
                    JOIN media_items m ON m.id = media_item_id
                    WHERE m.user_id = $1 AND watched_at >= $2 GROUP BY day"
            }
            Moments::Comments => {
                "SELECT (created_at AT TIME ZONE 'UTC')::date AS day, count(*) FROM comments
                    WHERE user_id = $1 AND created_at >= $2 GROUP BY day"
            }
            Moments::Added => {
                "SELECT (created_at AT TIME ZONE 'UTC')::date AS day, count(*) FROM media_items
                    WHERE user_id = $1 AND created_at >= $2 GROUP BY day"
            }
        };
        let count = sqlx::query_as(count).bind(id).bind(since);
        Ok(count.fetch_all(&mut *self.0).await?)
    }

    /// How many titles of each kind are in a library, in the kinds' own order.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn library_by_type(&mut self, id: i32) -> Result<Vec<(String, i64)>> {
        let count = "SELECT t.media_type::text, count(*) FROM media_items m
            JOIN titles t ON t.id = m.title_id WHERE m.user_id = $1
            GROUP BY t.media_type ORDER BY t.media_type";
        let count = sqlx::query_as(count).bind(id);
        Ok(count.fetch_all(&mut *self.0).await?)
    }

    /// How many titles of each status are in a library, in the order people go through them.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn library_by_status(&mut self, id: i32) -> Result<Vec<(String, i64)>> {
        let count = "SELECT status::text, count(*) FROM media_items WHERE user_id = $1
            GROUP BY status ORDER BY array_position(
                ARRAY['want_to_watch', 'watching', 'paused', 'completed', 'dropped'],
                media_items.status::text)";
        let count = sqlx::query_as(count).bind(id);
        Ok(count.fetch_all(&mut *self.0).await?)
    }

    /// The titles of a library, by name; only those of a kind or of a status where one is given.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn library_rows(
        &mut self,
        id: i32,
        (media_type, status): (Option<&str>, Option<&str>),
    ) -> Result<Vec<LibraryRow>> {
        let find = "SELECT t.title, t.year, t.media_type::text, m.status::text, m.rating
            FROM media_items m JOIN titles t ON t.id = m.title_id
            WHERE m.user_id = $1 AND ($2 IS NULL OR t.media_type = $2::mediatype)
                AND ($3 IS NULL OR m.status = $3::watchstatus)
            ORDER BY t.title";
        let find = sqlx::query_as(find).bind(id).bind(media_type).bind(status);
        Ok(find.fetch_all(&mut *self.0).await?)
    }

    /// How often an account called each route, the most called first.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn endpoints_of(&mut self, id: i32) -> Result<Vec<EndpointCount>> {
        let count = "SELECT method, path, sum(count)::bigint FROM endpoint_stats
            WHERE user_id = $1 GROUP BY method, path ORDER BY 3 DESC, method, path";
        let count = sqlx::query_as(count).bind(id);
        Ok(count.fetch_all(&mut *self.0).await?)
    }
}
