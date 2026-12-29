/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/27 21:29:42.717155
+ Revised: 	2026/12/29 17:07:26.614258
*/

//! The finished series of which some seasons weren't known when their owner finished them, so their
//! episodes are still to be marked.

use chrono::{DateTime, NaiveDate, Utc};
use sqlx::FromRow;

use super::Entry;
use super::moment::{Moment, Origin, WatchPlace};
use super::out::is_out;
use crate::{Database, Result, Work};

/// The episodes that an entry waits for.
#[derive(Debug, Clone, FromRow)]
pub struct LateSeasons {
    watched_at: DateTime<Utc>,
    utc_offset_minutes: Option<i16>,
}

impl LateSeasons {
    /// When its owner finished the series, which is when they saw the episodes.
    #[must_use]
    pub fn finished_at(&self) -> DateTime<Utc> {
        self.watched_at
    }

    /// The last day of which an episode was out for them then.
    #[must_use]
    pub fn day(&self) -> NaiveDate {
        self.moment(WatchPlace::default()).day()
    }

    /// The moment to mark them with.
    #[must_use]
    pub fn moment(&self, place: WatchPlace) -> Moment {
        Moment {
            at: self.watched_at,
            utc_offset: self.utc_offset_minutes.map(i32::from),
            origin: Origin::Bulk,
            place,
        }
    }
}

impl Work {
    /// Notes that the episodes of a series which aren't stored yet are to be marked in this entry, as
    /// seen at `moment`. What was noted of it before goes.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn await_seasons(&mut self, entry: i32, moment: &Moment) -> Result<()> {
        let note = "INSERT INTO late_seasons (media_item_id, watched_at, utc_offset_minutes)
            VALUES ($1, $2, $3)
            ON CONFLICT (media_item_id) DO UPDATE SET watched_at = excluded.watched_at,
                next_try = excluded.next_try, utc_offset_minutes = excluded.utc_offset_minutes";
        let note = sqlx::query(note).bind(entry).bind(moment.at);
        let note = note.bind(moment.utc_offset);
        note.execute(&mut *self.0).await?;
        Ok(())
    }

    /// Forgets that an entry waits for any.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn await_no_seasons(&mut self, entry: i32) -> Result<()> {
        let forget = sqlx::query("DELETE FROM late_seasons WHERE media_item_id = $1").bind(entry);
        forget.execute(&mut *self.0).await?;
        Ok(())
    }

    /// What an entry waits for; none when it doesn't. Its owner may say something else of it at any
    /// moment, so whoever marks by this holds the entry ([`Work::lock_entry`]).
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn late_seasons(&mut self, entry: i32) -> Result<Option<LateSeasons>> {
        let find = "SELECT watched_at, utc_offset_minutes FROM late_seasons
            WHERE media_item_id = $1";
        let find = sqlx::query_as(find).bind(entry);
        Ok(find.fetch_optional(&mut *self.0).await?)
    }

    /// The episodes that an entry which waits lacks, of those its owner can have seen: season and
    /// number. They are the ones that came since: an owner who takes a mark off ends the waiting
    /// ([`Work::unmark_episodes`]).
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn late_episodes(
        &mut self,
        entry: &Entry,
        late: &LateSeasons,
    ) -> Result<Vec<(i32, i32)>> {
        let list = concat!(
            "SELECT season, episode_number FROM episodes WHERE title_id = $2 AND ",
            is_out!("episodes", "$3", "$4", "$5"),
            " AND NOT EXISTS (SELECT FROM episode_watches
                WHERE media_item_id = $1 AND episode_watches.season = episodes.season
                    AND episode = episode_number)
            ORDER BY season, episode_number"
        );
        let list = sqlx::query_as(list)
            .bind(entry.id)
            .bind(entry.title.id)
            .bind(late.day())
            .bind(entry.user_id)
            .bind(late.watched_at);
        Ok(list.fetch_all(&mut *self.0).await?)
    }
}

impl Database {
    /// The entries whose seasons are to be asked for now, the longest due first, at most so many. The
    /// next time of each is `again`.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn take_late_seasons(&self, again: DateTime<Utc>, most: i64) -> Result<Vec<i32>> {
        let mut work = self.begin().await?;
        let take = "UPDATE late_seasons SET next_try = $1 WHERE media_item_id IN (
                SELECT media_item_id FROM late_seasons WHERE next_try <= now()
                ORDER BY next_try LIMIT $2 FOR UPDATE SKIP LOCKED)
            RETURNING media_item_id";
        let take = sqlx::query_scalar(take).bind(again).bind(most);
        let taken = take.fetch_all(&mut *work.0).await?;
        work.commit().await?;
        Ok(taken)
    }
}
