/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/27 14:47:16.447189
+ Revised: 	2026/12/27 23:59:23.092545
*/

//! Only the moments of the log and of the taps, for a calendar: which day each one fell on is the caller's to say.
//!
//! They read a span of an account, never its whole history. An entry's `last_watched_at` is its newest watch, so the
//! index on it leaves out every entry that wasn't touched since the span began. One without that date may have watches
//! all the same, so it is looked at.

use chrono::{DateTime, Utc};
use sqlx::FromRow;

use crate::{Result, Work};

/// When something was watched.
#[derive(Debug, Clone, Copy, PartialEq, Eq, FromRow)]
pub struct WatchedAt {
    /// The moment.
    pub at: DateTime<Utc>,
    /// The minutes the watcher's clock was ahead of UTC, if known.
    pub offset: Option<i16>,
}

/// The lines of the diary's log, each kind asked for through its own index: over the log as a whole
/// everybody's episodes are read.
const LOGGED: &str = "SELECT watched_at AS at, utc_offset_minutes AS offset
    FROM media_items JOIN episode_watches ON media_item_id = media_items.id
    WHERE user_id = $1 AND (last_watched_at >= $2 OR last_watched_at IS NULL)
        AND watched_at BETWEEN $2 AND $3
    UNION ALL
    SELECT last_watched_at, utc_offset_minutes
    FROM media_items JOIN titles ON titles.id = title_id
        LEFT JOIN LATERAL (SELECT utc_offset_minutes FROM watch_events
            WHERE media_item_id = media_items.id AND season IS NULL AND episode IS NULL
            ORDER BY watched_at DESC, id DESC LIMIT 1) AS newest ON true
    WHERE user_id = $1 AND last_watched_at BETWEEN $2 AND $3 AND status = 'completed'
        AND titles.media_type IN ('film', 'book')";

const TAPPED: &str = "SELECT watched_at AS at, utc_offset_minutes AS offset
    FROM watch_events JOIN media_items ON media_items.id = media_item_id
    WHERE user_id = $1 AND (last_watched_at >= $2 OR last_watched_at IS NULL) AND date_origin = 'marked'
        AND watched_at BETWEEN $2 AND $3";

/// Stops at the first one it finds. A film or book without a watch of its own isn't looked for: the ones from before
/// watches were kept. Nor does the event of a planned one count, which is only its grade.
const ANY_BEFORE: &str = "SELECT EXISTS (SELECT FROM media_items JOIN episode_watches
        ON media_item_id = media_items.id
        WHERE user_id = $1 AND watched_at < $2 + interval '1 day'
            AND watched_at + coalesce(utc_offset_minutes, $3) * interval '1 minute' < $2)
    OR EXISTS (SELECT FROM media_items JOIN watch_events ON media_item_id = media_items.id
        WHERE user_id = $1 AND watched_at < $2 + interval '1 day'
            AND (season IS NOT NULL OR status <> 'want_to_watch')
            AND watched_at + coalesce(utc_offset_minutes, $3) * interval '1 minute' < $2)";

type Span = (DateTime<Utc>, DateTime<Utc>);

impl Work {
    /// The moments of an account's log within a span.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn logged_moments(&mut self, user: i32, span: Span) -> Result<Vec<WatchedAt>> {
        let list = sqlx::query_as(LOGGED).bind(user).bind(span.0).bind(span.1);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    /// The moments an account tapped a watch within a span.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn tapped_moments(&mut self, user: i32, span: Span) -> Result<Vec<WatchedAt>> {
        let list = sqlx::query_as(TAPPED).bind(user).bind(span.0).bind(span.1);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    /// Whether an account watched anything before a day, given by its midnight as if in UTC. `offset` is the clock of
    /// a watch that has none, in minutes.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn watched_before(
        &mut self,
        user: i32,
        (midnight, offset): (DateTime<Utc>, i32),
    ) -> Result<bool> {
        let any = sqlx::query_scalar(ANY_BEFORE).bind(user).bind(midnight);
        Ok(any.bind(offset).fetch_one(&mut *self.0).await?)
    }
}
