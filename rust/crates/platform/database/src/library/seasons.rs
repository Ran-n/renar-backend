/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:07:07.428291
+ Revised: 	2026/12/29 17:07:26.933255
*/

//! Seasons that were watched whole, and the grades given to them.

use chrono::{NaiveDate, Utc};

use super::Entry;
use super::out::is_out;
use crate::{Result, Work};

impl Work {
    /// The seasons of an entry's series that its owner watched whole, or only the one asked
    /// about: every episode that is out for them by `today` is marked. A season without one is never
    /// whole, one still airing is while its owner keeps up.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn completed_seasons(
        &mut self,
        entry: &Entry,
        (season, today): (Option<i32>, NaiveDate),
    ) -> Result<Vec<i32>> {
        let list = concat!(
            "SELECT season FROM episodes AS e WHERE title_id = $2 AND ",
            is_out!("e", "$3", "$5"),
            " AND ($4::int IS NULL OR season = $4)
            GROUP BY season
            HAVING bool_and(EXISTS (SELECT FROM episode_watches AS w WHERE w.media_item_id = $1
                AND w.season = e.season AND w.episode = e.episode_number))
            ORDER BY season"
        );
        let list = sqlx::query_scalar(list)
            .bind(entry.id)
            .bind(entry.title.id)
            .bind(today)
            .bind(season)
            .bind(entry.user_id);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    /// The grades given to whole seasons, by season.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn season_ratings(&mut self, entry: i32) -> Result<Vec<(i32, i32)>> {
        let list = "SELECT season, rating FROM season_ratings WHERE media_item_id = $1
            ORDER BY season";
        let list = sqlx::query_as(list).bind(entry);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    /// Gives a season a grade, or another one.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn set_season_rating(
        &mut self,
        entry: i32,
        (season, rating): (i32, i32),
    ) -> Result<()> {
        let set = "INSERT INTO season_ratings
                (media_item_id, season, rating, created_at, updated_at)
            VALUES ($1, $2, $3, $4, $4)
            ON CONFLICT ON CONSTRAINT uq_item_season_rating
            DO UPDATE SET rating = excluded.rating, updated_at = excluded.updated_at
                WHERE season_ratings.rating IS DISTINCT FROM excluded.rating";
        let set = sqlx::query(set)
            .bind(entry)
            .bind(season)
            .bind(rating)
            .bind(Utc::now());
        set.execute(&mut *self.0).await?;
        Ok(())
    }

    /// Takes a season's grade away. Whether there was one.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn clear_season_rating(&mut self, entry: i32, season: i32) -> Result<bool> {
        let clear = "DELETE FROM season_ratings WHERE media_item_id = $1 AND season = $2";
        let clear = sqlx::query(clear).bind(entry).bind(season);
        Ok(clear.execute(&mut *self.0).await?.rows_affected() > 0)
    }
}
