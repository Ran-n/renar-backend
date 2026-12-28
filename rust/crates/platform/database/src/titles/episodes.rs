/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:07.186665
+ Revised: 	2026/12/28 00:58:24.836364
*/

//! The episodes of series.

use chrono::{NaiveDate, Utc};
use sqlx::FromRow;

use crate::{Result, Work};

/// An episode as a catalogue has it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NewEpisode {
    /// Its season.
    pub season: i32,
    /// Its number there.
    pub number: i32,
    /// Its name.
    pub name: Option<String>,
    /// The day it is shown.
    pub air_date: Option<NaiveDate>,
    /// How long it runs.
    pub runtime: Option<i32>,
}

/// What is stored of a season.
#[derive(Debug, Clone, Copy, PartialEq, Eq, FromRow)]
pub struct SeasonState {
    /// The number of its last episode.
    pub last: i32,
    /// The day that one was shown.
    pub shown_on: Option<NaiveDate>,
    /// Whether it is known how long any of its episodes runs.
    pub has_runtimes: bool,
}

impl Work {
    /// Keeps episodes of a series, new ones and those that changed. Gives how many are new. A
    /// runtime that isn't told any more stays.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn store_episodes(&mut self, title: i32, episodes: &[NewEpisode]) -> Result<usize> {
        let list = |read: fn(&NewEpisode) -> i32| episodes.iter().map(read).collect::<Vec<_>>();
        let names: Vec<Option<&str>> = episodes.iter().map(|one| one.name.as_deref()).collect();
        let days: Vec<Option<NaiveDate>> = episodes.iter().map(|one| one.air_date).collect();
        let runtimes: Vec<Option<i32>> = episodes.iter().map(|one| one.runtime).collect();
        // Those that are there as they are aren't offered: each would use up a number.
        let store = "WITH given AS (SELECT DISTINCT ON (season, number) *
                FROM unnest($2::int[], $3::int[], $4::text[], $5::date[], $6::int[]) WITH ORDINALITY
                    AS given (season, number, name, day, runtime, place)
                ORDER BY season, number, place)
            INSERT INTO episodes
                (title_id, season, episode_number, name, air_date, runtime_minutes, updated_at)
            SELECT $1, season, number, name, day, runtime, $7 FROM given
            WHERE NOT EXISTS (SELECT FROM episodes AS kept
                WHERE title_id = $1 AND kept.season = given.season AND episode_number = number
                    AND (kept.name, air_date, runtime_minutes) IS NOT DISTINCT FROM
                        (given.name, day, coalesce(runtime, runtime_minutes)))
            ORDER BY season, number
            ON CONFLICT ON CONSTRAINT uq_episode_key DO UPDATE SET name = excluded.name,
                air_date = excluded.air_date, updated_at = excluded.updated_at,
                runtime_minutes = coalesce(excluded.runtime_minutes, episodes.runtime_minutes)
            WHERE (episodes.name, episodes.air_date, episodes.runtime_minutes) IS DISTINCT FROM
                (excluded.name, excluded.air_date,
                coalesce(excluded.runtime_minutes, episodes.runtime_minutes))
            RETURNING xmax = 0";
        let store = sqlx::query_scalar(store)
            .bind(title)
            .bind(list(|one| one.season))
            .bind(list(|one| one.number))
            .bind(names)
            .bind(days)
            .bind(runtimes)
            .bind(Utc::now());
        let new: Vec<bool> = store.fetch_all(&mut *self.0).await?;
        Ok(new.into_iter().filter(|is_new| *is_new).count())
    }

    /// What is stored of a season; none when nothing is.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn season_state(&mut self, title: i32, season: i32) -> Result<Option<SeasonState>> {
        let find = "SELECT episode_number AS last, air_date AS shown_on,
                EXISTS (SELECT FROM episodes WHERE title_id = $1 AND season = $2
                    AND runtime_minutes IS NOT NULL) AS has_runtimes
            FROM episodes WHERE title_id = $1 AND season = $2
            ORDER BY episode_number DESC LIMIT 1";
        let find = sqlx::query_as(find).bind(title).bind(season);
        Ok(find.fetch_optional(&mut *self.0).await?)
    }

    /// Which of these seasons have episodes stored.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn known_seasons(&mut self, title: i32, seasons: &[i32]) -> Result<Vec<i32>> {
        let list = "SELECT DISTINCT season FROM episodes WHERE title_id = $1 AND season = ANY($2)";
        let list = sqlx::query_scalar(list).bind(title).bind(seasons);
        Ok(list.fetch_all(&mut *self.0).await?)
    }
}
