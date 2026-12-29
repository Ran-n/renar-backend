/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/26 18:36:25.401368
+ Revised: 	2026/12/29 23:41:40.077841
*/

//! How many episodes of their series entries have, and how many are left to see.

use std::collections::HashMap;

use chrono::Utc;
use renar_model_library::{EpisodeCounts, Status};
use sqlx::FromRow;

use super::out::{Eyes, early, hidden_marks, is_out};
use super::standing::{specials, unlisted};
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
    /// out: a film, a book, or a series whose episodes aren't known. What leaked, and what they
    /// saw before it aired, is only told to its owner.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn episode_counts(
        &mut self,
        (entries, eyes): (&[i32], Eyes),
    ) -> Result<HashMap<i32, EpisodeCounts>> {
        let list = concat!(
            "SELECT media_items.id, status::text AS status, aired, episodes_watched
                - ",
            specials!(),
            " - (CASE WHEN $3 THEN ",
            unlisted!(),
            " + ",
            early!("$2", "media_items.user_id"),
            " ELSE ",
            unlisted!(told),
            " + (SELECT count(*)::int ",
            hidden_marks!(),
            " WHERE mark.season > 0) END) AS watched
            FROM media_items JOIN titles ON titles.id = title_id
            CROSS JOIN LATERAL (SELECT count(*) AS known,
                    (count(*) FILTER (WHERE ",
            is_out!(
                "episodes",
                "$2",
                "(CASE WHEN $3 THEN media_items.user_id END)"
            ),
            "))::int AS aired
                FROM episodes WHERE title_id = titles.id AND season > 0) AS shown
            WHERE media_items.id = ANY($1) AND media_type = 'tv_show' AND known > 0"
        );
        let list = sqlx::query_as(list)
            .bind(entries)
            .bind(Utc::now().date_naive())
            .bind(eyes == Eyes::Owner);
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
