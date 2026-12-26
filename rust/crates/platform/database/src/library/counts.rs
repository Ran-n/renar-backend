/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/26 18:36:25.401368
+ Revised: 	2026/12/26 19:24:45.618246
*/

//! How many episodes of their series entries have, and how many are left to see.

use std::collections::HashMap;

use chrono::Utc;
use renar_model_library::{EpisodeCounts, Status};
use sqlx::FromRow;

use crate::{Result, Work};

#[derive(FromRow)]
struct Row {
    id: i32,
    #[sqlx(try_from = "String")]
    status: Status,
    aired: i32,
    watched: i32,
}

impl Work {
    /// The counts of these entries by their number, all in one query. One without counts is left
    /// out: a film, a book, or a series whose episodes aren't known.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn episode_counts(&mut self, entries: &[i32]) -> Result<HashMap<i32, EpisodeCounts>> {
        let list = "WITH chosen AS (
                SELECT media_items.id, title_id, status, episodes_watched
                FROM media_items JOIN titles ON titles.id = title_id
                WHERE media_items.id = ANY($1) AND media_type = 'tv_show')
            SELECT id, status::text AS status, aired,
                episodes_watched - coalesce(specials, 0) AS watched
            FROM chosen JOIN (
                SELECT title_id, (count(*) FILTER (WHERE air_date <= $2))::int AS aired
                FROM episodes WHERE season > 0 AND title_id IN (SELECT title_id FROM chosen)
                GROUP BY title_id) AS shown USING (title_id)
            LEFT JOIN (
                SELECT media_item_id, count(*)::int AS specials FROM episode_watches
                WHERE season <= 0 AND media_item_id IN (SELECT id FROM chosen)
                GROUP BY media_item_id) AS seen ON media_item_id = id";
        let list = sqlx::query_as(list)
            .bind(entries)
            .bind(Utc::now().date_naive());
        let rows: Vec<Row> = list.fetch_all(&mut *self.0).await?;
        let counts = |row: Row| {
            (
                row.id,
                EpisodeCounts::of(row.status, row.aired, row.watched),
            )
        };
        Ok(rows.into_iter().map(counts).collect())
    }
}
