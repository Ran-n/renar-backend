/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:42:53.564853
+ Revised: 	2026/12/25 17:42:53.564853
*/

//! When an entry was last watched, kept as watches come and go.

use chrono::{DateTime, Utc};
use renar_model_titles::Kind;

use crate::library::Entry;
use crate::{Result, Work};

impl Work {
    /// The date of the newest watch of an entry, episode or whole.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn newest_watch_at(&mut self, entry: i32) -> Result<Option<DateTime<Utc>>> {
        let find = "SELECT greatest(
            (SELECT max(watched_at) FROM episode_watches WHERE media_item_id = $1),
            (SELECT max(watched_at) FROM watch_events WHERE media_item_id = $1))";
        let find = sqlx::query_scalar(find).bind(entry);
        Ok(find.fetch_one(&mut *self.0).await?)
    }

    async fn stamp_last_watched(&mut self, entry: i32, at: Option<DateTime<Utc>>) -> Result<()> {
        let stamp = "UPDATE media_items SET last_watched_at = $2, updated_at = $3
            WHERE id = $1 AND last_watched_at IS DISTINCT FROM $2";
        let stamp = sqlx::query(stamp).bind(entry).bind(at).bind(Utc::now());
        stamp.execute(&mut *self.0).await?;
        Ok(())
    }

    /// Sets when an entry was last watched to its newest watch. One with no watch at all, such as
    /// a series whose progress was typed in, keeps what it has.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn refresh_last_watched(&mut self, entry: i32) -> Result<()> {
        match self.newest_watch_at(entry).await? {
            Some(newest) => self.stamp_last_watched(entry, Some(newest)).await,
            None => Ok(()),
        }
    }

    /// The same after a watch was taken away: with none left the date goes, so the diary keeps no
    /// watch that isn't there. A series with episodes counted but none marked keeps it: it dates
    /// that count.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn reset_last_watched(&mut self, entry: &Entry) -> Result<()> {
        let newest = self.newest_watch_at(entry.id).await?;
        let is_typed_in = entry.title.kind == Kind::Series && entry.episodes_watched != 0;
        if newest.is_none() && is_typed_in {
            return Ok(());
        }
        self.stamp_last_watched(entry.id, newest).await
    }
}
