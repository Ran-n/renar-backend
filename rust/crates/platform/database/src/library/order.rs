/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:01:23.233175
+ Revised: 	2026/12/27 21:29:40.771158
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

use chrono::Utc;

use super::listing::{Listed, bind_listed, listed_entries};
use crate::{Result, Work};

/// The episodes of the outer entry's series that aired after its position and aren't marked. The
/// specials don't count. `$6` is today.
macro_rules! unwatched {
    () => {
        "FROM episodes AS e WHERE e.title_id = media_items.title_id AND e.season > 0
            AND e.air_date <= $6
            AND (media_items.current_season IS NULL OR media_items.current_episode IS NULL
                OR (e.season, e.episode_number)
                    > (media_items.current_season, media_items.current_episode))
            AND NOT EXISTS (SELECT FROM episode_watches AS w
                WHERE w.media_item_id = media_items.id AND w.season = e.season
                    AND w.episode = e.episode_number)"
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
            "SELECT id FROM (SELECT media_items.id AS id,
                (SELECT max(e.air_date) ",
            unwatched!(),
            "   AND media_items.last_watched_at IS NOT NULL
                    AND e.air_date > media_items.last_watched_at::date) AS newest,
                row_number() OVER (ORDER BY media_items.last_watched_at DESC NULLS LAST,
                    media_items.id DESC) AS position
            FROM media_items JOIN titles ON titles.id = media_items.title_id WHERE ",
            listed_entries!(),
            " AND (titles.media_type <> 'tv_show'
                OR NOT EXISTS (SELECT FROM episodes AS e WHERE e.title_id = media_items.title_id
                    AND e.season > 0 AND e.air_date <= $6)
                OR EXISTS (SELECT ",
            unwatched!(),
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
        let stamp = "UPDATE media_items SET last_watched_at = watched.latest, updated_at = $2
            FROM (SELECT id, greatest(
                    (SELECT max(watched_at) FROM episode_watches WHERE media_item_id = mine.id),
                    (SELECT max(watched_at) FROM watch_events WHERE media_item_id = mine.id
                        AND mine.status <> 'want_to_watch')) AS latest
                FROM media_items AS mine WHERE user_id = $1) AS watched
            WHERE media_items.id = watched.id
                AND watched.latest > coalesce(media_items.last_watched_at, 'epoch'::timestamptz)";
        let stamp = sqlx::query(stamp).bind(user).bind(Utc::now());
        Ok(stamp.execute(&mut *self.0).await?.rows_affected())
    }
}
