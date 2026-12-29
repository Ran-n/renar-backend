/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:01:23.233175
+ Revised: 	2026/12/29 23:41:40.106328
*/

//! The home page's "watch next": which entries it shows and in what order. First what was watched
//! last; then the series with a new episode, one that aired after their owner last watched and
//! wasn't watched, newest first; then the rest by the last watch, and last those never watched.
//! Ties go to the newest entry, so pages never overlap.
//!
//! A series whose owner saw everything that aired after their position is left out until an
//! episode airs. That is read from the episodes, not from the status, which only changes when
//! something is written. Gaps behind the position don't count: whoever follows a series from a
//! late season has no earlier episode "next".
//!
//! For an account that shows leaks, one that got out early is new from the moment it was opened, not
//! from the day it is to air.

use chrono::{DateTime, Utc};

use super::listing::{Listed, bind_listed, listed_entries};
use super::out::{is_open, is_out, shows_leaks};
use crate::{Result, Work};

/// The episodes `e` of the outer entry's series, from these tables and with this condition, that come
/// after its position and aren't marked. The specials don't count.
macro_rules! unwatched {
    ($tables:literal, $($which:expr),+) => {
        concat!(
            "FROM ", $tables, " WHERE e.title_id = media_items.title_id AND e.season > 0
            AND ", $($which,)+ "
            AND (media_items.current_season IS NULL OR media_items.current_episode IS NULL
                OR (e.season, e.episode_number)
                    > (media_items.current_season, media_items.current_episode))
            AND NOT EXISTS (SELECT FROM episode_watches AS w
                WHERE w.media_item_id = media_items.id AND w.season = e.season
                    AND w.episode = e.episode_number)"
        )
    };
}

/// The day of the newest one that came after the outer entry was last watched. `$1` is its owner and
/// `$6` today.
macro_rules! newest {
    () => {
        concat!(
            "greatest((SELECT max(e.air_date) ",
            unwatched!(
                "episodes AS e",
                "e.air_date <= $6 AND e.air_date > media_items.last_watched_at::date"
            ),
            "), (SELECT max(leak.opened_at)::date ",
            unwatched!(
                "episode_leaks AS leak JOIN episodes AS e USING (title_id, season, episode_number)",
                is_open!(),
                " AND (e.air_date <= $6) IS NOT TRUE
                    AND leak.opened_at > media_items.last_watched_at AND ",
                shows_leaks!("$1")
            ),
            "))"
        )
    };
}

/// Gives the entries that fit their newest watch as the date they were last watched, where it is newer.
/// `$2` is now.
macro_rules! restamp {
    ($which:literal) => {
        concat!(
            "UPDATE media_items SET last_watched_at = watched.latest, updated_at = $2
            FROM (SELECT id, greatest(
                    (SELECT max(watched_at) FROM episode_watches WHERE media_item_id = mine.id),
                    (SELECT max(watched_at) FROM watch_events WHERE media_item_id = mine.id
                        AND mine.status <> 'want_to_watch')) AS latest
                FROM media_items AS mine WHERE ",
            $which,
            ") AS watched
            WHERE media_items.id = watched.id
                AND watched.latest > coalesce(media_items.last_watched_at, 'epoch'::timestamptz)"
        )
    };
}

impl Work {
    /// The numbers of a page of "watch next", in its order, of the entries a filter lets through.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn watch_next(
        &mut self,
        listed: &Listed,
        (limit, offset): (i64, i64),
    ) -> Result<Vec<i32>> {
        let page = concat!(
            "SELECT id FROM (SELECT media_items.id AS id, ",
            newest!(),
            " AS newest,
                row_number() OVER (ORDER BY media_items.last_watched_at DESC NULLS LAST,
                    media_items.id DESC) AS position
            FROM media_items JOIN titles ON titles.id = media_items.title_id WHERE ",
            listed_entries!(),
            " AND (titles.media_type <> 'tv_show'
                OR NOT EXISTS (SELECT FROM episodes AS e WHERE e.title_id = media_items.title_id
                    AND e.season > 0 AND ",
            is_out!("e", "$6", "$1"),
            ")
                OR EXISTS (SELECT ",
            unwatched!("episodes AS e", is_out!("e", "$6", "$1")),
            "))) AS ranked
            ORDER BY position <> 1, newest IS NULL, newest DESC NULLS LAST, position
            LIMIT $7 OFFSET $8"
        );
        let page = bind_listed(sqlx::query_scalar(page), listed)
            .bind(Utc::now().date_naive())
            .bind(limit)
            .bind(offset);
        Ok(page.fetch_all(&mut *self.0).await?)
    }

    /// Sets when each of someone's entries was last watched to its newest watch, where that is newer
    /// than what it has: imports write watches with their real dates. No date goes back. The event of
    /// a planned film or book may be only its grade, so it doesn't count. Gives how many changed.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn restamp_last_watched(&mut self, user: i32) -> Result<u64> {
        let stamp = sqlx::query(restamp!("user_id = $1")).bind(user);
        let stamp = stamp.bind(Utc::now()).execute(&mut *self.0).await?;
        Ok(stamp.rows_affected())
    }

    /// Has the entries that changed since a moment and were ever watched count as changed now, together. The
    /// lists go by that, so what an import brought as watched comes before what it brought as planned.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn raise_watched(&mut self, user: i32, since: DateTime<Utc>) -> Result<()> {
        // A change that others aren't to know of goes on being one (`early_statuses`).
        let raise = "WITH hidden AS (UPDATE early_statuses AS kept SET updated_at = $3 FROM media_items AS mine
                WHERE mine.id = media_item_id AND user_id = $1 AND mine.updated_at >= $2
                    AND last_watched_at IS NOT NULL AND kept.updated_at = mine.updated_at)
            UPDATE media_items SET updated_at = $3
            WHERE user_id = $1 AND updated_at >= $2 AND last_watched_at IS NOT NULL";
        let raise = sqlx::query(raise).bind(user).bind(since).bind(Utc::now());
        raise.execute(&mut *self.0).await?;
        Ok(())
    }

    /// Dates one entry, which the caller holds, by its newest watch, as [`Work::restamp_last_watched`] does
    /// all. Whether it changed.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn restamp_entry(&mut self, entry: i32) -> Result<bool> {
        let stamp = sqlx::query(restamp!("id = $1")).bind(entry);
        let stamp = stamp.bind(Utc::now()).execute(&mut *self.0).await?;
        Ok(stamp.rows_affected() > 0)
    }
}
