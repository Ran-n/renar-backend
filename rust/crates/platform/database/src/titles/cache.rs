/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:06.731182
+ Revised: 	2026/12/28 08:29:14.073461
*/

//! The film catalogue's answers about titles, kept whole.

use chrono::{DateTime, Utc};
use renar_model_titles::Kind;
use serde_json::{Map, Value};
use sqlx::FromRow;
use sqlx::types::Json;

use crate::{Result, Work};

/// The season of what is about a whole title.
pub const NO_SEASON: i32 = -1;

/// Which answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CacheSlot<'a> {
    /// `details`, `credits` or `season`.
    pub kind: &'a str,
    /// The season, or [`NO_SEASON`].
    pub season: i32,
    /// The language it was asked in.
    pub language: &'a str,
}

/// An answer that was kept.
#[derive(Debug, Clone, PartialEq, FromRow)]
pub struct Stored {
    /// It.
    #[sqlx(json)]
    pub payload: Map<String, Value>,
    /// When it was given.
    pub fetched_at: DateTime<Utc>,
}

impl Work {
    /// The answer kept in a slot.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn stored_answer(
        &mut self,
        title: i32,
        slot: CacheSlot<'_>,
    ) -> Result<Option<Stored>> {
        let find = "SELECT payload, fetched_at FROM tmdb_cache
            WHERE title_id = $1 AND kind = $2 AND season = $3 AND language = $4";
        let find = sqlx::query_as(find)
            .bind(title)
            .bind(slot.kind)
            .bind(slot.season)
            .bind(slot.language);
        Ok(find.fetch_optional(&mut *self.0).await?)
    }

    /// Keeps an answer in a slot, in place of the one before.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn store_answer(
        &mut self,
        title: i32,
        slot: CacheSlot<'_>,
        payload: &Map<String, Value>,
    ) -> Result<()> {
        let store = "INSERT INTO tmdb_cache (title_id, kind, season, language, payload, fetched_at)
            VALUES ($1, $2, $3, $4, $5, $6)
            ON CONFLICT ON CONSTRAINT uq_tmdb_cache_key
            DO UPDATE SET payload = excluded.payload, fetched_at = excluded.fetched_at";
        let store = sqlx::query(store)
            .bind(title)
            .bind(slot.kind)
            .bind(slot.season)
            .bind(slot.language)
            .bind(Json(payload))
            .bind(Utc::now());
        store.execute(&mut *self.0).await?;
        Ok(())
    }

    /// Deletes every answer that was kept of a title: they are about the number it had, and its next one
    /// is another film or series there.
    pub(crate) async fn forget_answers(&mut self, title: i32) -> Result<()> {
        let forget = sqlx::query("DELETE FROM tmdb_cache WHERE title_id = $1").bind(title);
        forget.execute(&mut *self.0).await?;
        Ok(())
    }

    /// The names titles have in a language, of those whose details were ever asked for in it.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn translated_titles(
        &mut self,
        titles: &[i32],
        language: &str,
    ) -> Result<Vec<(i32, String)>> {
        let list = "SELECT title_id, name FROM tmdb_cache
            WHERE title_id = ANY($1) AND kind = 'details' AND language = $2 AND name IS NOT NULL";
        let list = sqlx::query_as(list).bind(titles).bind(language);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    /// The kinds of these titles and their numbers at the film catalogue: of the first so many, in
    /// their order, that have one.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn numbers_of(&mut self, titles: &[i32], most: i64) -> Result<Vec<(i32, Kind, i32)>> {
        let list = "SELECT titles.id, media_type::text, tmdb_id
            FROM unnest($1::int[]) WITH ORDINALITY AS given (id, place) JOIN titles USING (id)
            WHERE tmdb_id IS NOT NULL ORDER BY place LIMIT $2";
        let list = sqlx::query_as(list).bind(titles).bind(most);
        let rows: Vec<(i32, String, i32)> = list.fetch_all(&mut *self.0).await?;
        let read =
            |(id, kind, number): (i32, String, i32)| Some((id, Kind::of_stored(&kind)?, number));
        Ok(rows.into_iter().filter_map(read).collect())
    }
}
