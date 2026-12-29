/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:01:23.175016
+ Revised: 	2026/12/29 18:33:56.218465
*/

//! The episodes someone marked as watched.

use chrono::{DateTime, NaiveDate, Utc};
use sqlx::FromRow;

use super::Entry;
use super::out::is_out;
use crate::{Result, Work};

/// An episode that was watched.
#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct EpisodeWatch {
    /// Its season.
    pub season: i32,
    /// Its number there.
    pub episode: i32,
    /// The grade given to it.
    pub rating: Option<i32>,
    /// When it was watched first.
    pub watched_at: Option<DateTime<Utc>>,
    /// The clock it was seen on.
    pub utc_offset_minutes: Option<i32>,
    /// What it was watched on.
    pub screen: Option<String>,
    /// The service it came from.
    pub provider_id: Option<i32>,
}

macro_rules! watch_columns {
    () => {
        "SELECT season, episode, rating, watched_at,
            utc_offset_minutes::int AS utc_offset_minutes, screen::text AS screen, provider_id FROM episode_watches WHERE media_item_id = $1"
    };
}
impl Work {
    /// The episodes of an entry that are marked, by season and number.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn episode_watches(&mut self, entry: i32) -> Result<Vec<EpisodeWatch>> {
        let list = concat!(watch_columns!(), " ORDER BY season, episode");
        let list = sqlx::query_as(list).bind(entry);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    /// One of them.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn episode_watch(
        &mut self,
        entry: i32,
        (season, episode): (i32, i32),
    ) -> Result<Option<EpisodeWatch>> {
        let find = concat!(watch_columns!(), " AND season = $2 AND episode = $3");
        let find = sqlx::query_as(find).bind(entry).bind(season).bind(episode);
        Ok(find.fetch_optional(&mut *self.0).await?)
    }

    /// Takes the marks of episodes away, with every time they were watched: one left behind
    /// would be counted beside the first of a new mark. Whether any was marked.
    ///
    /// Whoever does that to a finished series no longer says to have seen all of it, so nothing more
    /// of it is marked by itself ([`Work::await_seasons`]).
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn unmark_episodes(
        &mut self,
        entry: i32,
        (season, episodes): (i32, &[i32]),
    ) -> Result<bool> {
        let unmark = "DELETE FROM episode_watches
            WHERE media_item_id = $1 AND season = $2 AND episode = ANY($3) RETURNING episode";
        let unmark = sqlx::query_scalar(unmark)
            .bind(entry)
            .bind(season)
            .bind(episodes);
        let gone: Vec<i32> = unmark.fetch_all(&mut *self.0).await?;
        let events = "DELETE FROM watch_events
            WHERE media_item_id = $1 AND season = $2 AND episode = ANY($3)";
        let events = sqlx::query(events).bind(entry).bind(season).bind(&gone);
        events.execute(&mut *self.0).await?;
        self.await_no_seasons(entry).await?;
        Ok(!gone.is_empty())
    }

    /// The first of these episodes of a season of an entry's series that is still to air after `today`,
    /// with its day, unless it leaked and its owner is to know, or is marked already. One nobody knows, or
    /// without a day, may have aired.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn first_unaired(
        &mut self,
        entry: &Entry,
        (season, episodes): (i32, &[i32]),
        today: NaiveDate,
    ) -> Result<Option<(i32, NaiveDate)>> {
        let find = concat!(
            "SELECT episode_number, air_date FROM episodes
            WHERE title_id = $1 AND season = $2 AND episode_number = ANY($3) AND air_date > $4
                AND NOT ",
            is_out!("episodes", "$4", "$5"),
            " AND NOT EXISTS (SELECT FROM episode_watches AS mark WHERE media_item_id = $6
                    AND mark.season = $2 AND mark.episode = episode_number)
            ORDER BY episode_number LIMIT 1"
        );
        let find = sqlx::query_as(find)
            .bind(entry.title.id)
            .bind(season)
            .bind(episodes)
            .bind(today)
            .bind(entry.user_id)
            .bind(entry.id);
        Ok(find.fetch_optional(&mut *self.0).await?)
    }

    /// How often each episode of an entry was watched again.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn rewatch_counts(&mut self, entry: i32) -> Result<Vec<(i32, i32, i64)>> {
        let list = "SELECT season, episode, count(*) FROM watch_events
            WHERE media_item_id = $1 AND season IS NOT NULL AND episode IS NOT NULL
                AND is_initial IS NOT TRUE
            GROUP BY season, episode";
        let list = sqlx::query_as(list).bind(entry);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    /// How often the whole title was watched again.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn rewatch_count(&mut self, entry: i32) -> Result<i64> {
        let count = "SELECT count(*) FROM watch_events
            WHERE media_item_id = $1 AND season IS NULL AND is_initial IS NOT TRUE";
        let count = sqlx::query_scalar(count).bind(entry);
        Ok(count.fetch_one(&mut *self.0).await?)
    }
}
