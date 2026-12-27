/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:09:55.707617
+ Revised: 	2026/12/27 16:49:20.959778
*/

//! The log of what someone watched: every episode, and every finished film and book, once.

use chrono::{DateTime, NaiveDate, Utc};
use sqlx::FromRow;

use crate::{Result, Work};

/// Which part of the log.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Days {
    /// Whose.
    pub user: i32,
    /// Only `film`, `episode` or `book`.
    pub kind: Option<&'static str>,
    /// From this day, included.
    pub since: Option<NaiveDate>,
    /// Up to this day, included.
    pub until: Option<NaiveDate>,
    /// The offset of a watch that has none, at the start and at the end, in minutes.
    pub offsets: (i32, i32),
}

/// One line of the log.
#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct Logged {
    /// `film`, `episode` or `book`.
    pub kind: String,
    /// The entry.
    pub item_id: i32,
    /// The season of an episode.
    pub season: Option<i32>,
    /// Its number.
    pub episode: Option<i32>,
    /// When.
    pub watched_at: DateTime<Utc>,
    /// The grade.
    pub rating: Option<i32>,
    /// The clock it was seen on.
    pub utc_offset_minutes: Option<i32>,
    /// Where the date comes from.
    pub date_origin: Option<String>,
    /// What it was watched on.
    pub screen: Option<String>,
    /// The service it came from.
    pub provider_id: Option<i32>,
}

/// Every line of the account `$1`: an episode by its mark, a film or book by the date it was
/// finished, with the clock and the place of its newest watch as a whole.
macro_rules! log {
    () => {
        "SELECT 'episode' AS kind, media_item_id AS item_id, season, episode, watched_at,
                episode_watches.rating, episode_watches.id AS row_id, utc_offset_minutes,
                date_origin, screen, provider_id
            FROM episode_watches JOIN media_items ON media_items.id = media_item_id
            WHERE user_id = $1 AND watched_at IS NOT NULL
        UNION ALL
        SELECT CASE titles.media_type WHEN 'film' THEN 'film' ELSE 'book' END, media_items.id,
                NULL, NULL, last_watched_at, rating, media_items.id, utc_offset_minutes,
                date_origin, screen, provider_id
            FROM media_items JOIN titles ON titles.id = title_id
            LEFT JOIN LATERAL (SELECT utc_offset_minutes, date_origin, screen, provider_id
                FROM watch_events WHERE media_item_id = media_items.id AND season IS NULL
                    AND episode IS NULL
                ORDER BY watched_at DESC, id DESC LIMIT 1) AS newest ON true
            WHERE user_id = $1 AND titles.media_type IN ('film', 'book')
                AND status = 'completed' AND last_watched_at IS NOT NULL"
    };
}

mod moments;

pub use moments::WatchedAt;

impl Work {
    /// A page of the log, newest first by the clock each watch was seen on.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn diary(&mut self, days: Days, (limit, offset): (i64, i64)) -> Result<Vec<Logged>> {
        let page = concat!(
            "SELECT kind, item_id, season, episode, watched_at, rating,
                utc_offset_minutes::int AS utc_offset_minutes,
                date_origin::text AS date_origin, screen::text AS screen, provider_id
            FROM (",
            log!(),
            ") AS watches
            WHERE ($2::text IS NULL OR kind = $2)
                AND ($3::date IS NULL
                    OR watched_at + coalesce(utc_offset_minutes, $5) * interval '1 minute'
                        >= $3::date::timestamp AT TIME ZONE 'UTC')
                AND ($4::date IS NULL
                    OR watched_at + coalesce(utc_offset_minutes, $6) * interval '1 minute'
                        < ($4::date + 1)::timestamp AT TIME ZONE 'UTC')
            ORDER BY watched_at + coalesce(utc_offset_minutes, $5) * interval '1 minute' DESC,
                kind, season DESC, episode DESC, row_id DESC
            LIMIT $7 OFFSET $8"
        );
        let page = sqlx::query_as(page)
            .bind(days.user)
            .bind(days.kind)
            .bind(days.since)
            .bind(days.until)
            .bind(days.offsets.0)
            .bind(days.offsets.1)
            .bind(limit)
            .bind(offset);
        Ok(page.fetch_all(&mut *self.0).await?)
    }

    /// The names of these episodes, each given by its title, season and number.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn episode_names(
        &mut self,
        episodes: &[(i32, i32, i32)],
    ) -> Result<Vec<(i32, i32, i32, Option<String>)>> {
        let titles: Vec<i32> = episodes.iter().map(|one| one.0).collect();
        let seasons: Vec<i32> = episodes.iter().map(|one| one.1).collect();
        let numbers: Vec<i32> = episodes.iter().map(|one| one.2).collect();
        let list = "SELECT title_id, season, episode_number, name FROM episodes
            WHERE (title_id, season, episode_number)
                IN (SELECT * FROM unnest($1::int[], $2::int[], $3::int[]))";
        let list = sqlx::query_as(list)
            .bind(titles)
            .bind(seasons)
            .bind(numbers);
        Ok(list.fetch_all(&mut *self.0).await?)
    }
}
