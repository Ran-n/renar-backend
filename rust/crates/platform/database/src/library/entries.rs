/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:05.911653
+ Revised: 	2026/12/25 16:38:47.964901
*/

//! The entries themselves.

use renar_model_titles::Kind;

use crate::{Result, Work};

/// Everything that belongs to an entry. The history of its status goes by itself.
const PARTS: [&str; 5] = [
    "DELETE FROM episode_watches WHERE media_item_id = ANY($1)",
    "DELETE FROM season_ratings WHERE media_item_id = ANY($1)",
    "DELETE FROM watch_events WHERE media_item_id = ANY($1)",
    "DELETE FROM notifications WHERE media_item_id = ANY($1)",
    "DELETE FROM episode_custom_stills WHERE media_item_id = ANY($1)",
];

impl Work {
    /// Deletes entries with all that belongs to them. Gives the pictures that were taken down with
    /// them, to be dropped once this is committed.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn delete_entries(&mut self, entries: &[i32]) -> Result<Vec<i32>> {
        if entries.is_empty() {
            return Ok(Vec::new());
        }
        let pictures = "SELECT DISTINCT picture FROM (
                SELECT custom_poster_image_id AS picture FROM media_items WHERE id = ANY($1)
                UNION ALL SELECT custom_backdrop_image_id FROM media_items WHERE id = ANY($1)
                UNION ALL SELECT still_image_id FROM episode_custom_stills
                    WHERE media_item_id = ANY($1)) AS hung
            WHERE picture IS NOT NULL ORDER BY picture";
        let pictures = sqlx::query_scalar(pictures).bind(entries);
        let pictures = pictures.fetch_all(&mut *self.0).await?;
        for part in PARTS {
            sqlx::query(part)
                .bind(entries)
                .execute(&mut *self.0)
                .await?;
        }
        let entries = sqlx::query("DELETE FROM media_items WHERE id = ANY($1)").bind(entries);
        entries.execute(&mut *self.0).await?;
        Ok(pictures)
    }

    /// The pictures someone put in place of the posters of films or series they have: the film
    /// catalogue's number of each, and the hash of the picture.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn own_posters(
        &mut self,
        user: i32,
        (kind, numbers): (Kind, &[i32]),
    ) -> Result<Vec<(i32, String)>> {
        let list = "SELECT tmdb_id, hash FROM media_items
            JOIN titles ON titles.id = title_id
            JOIN images ON images.id = custom_poster_image_id
            WHERE user_id = $1 AND media_type = $2::mediatype AND tmdb_id = ANY($3)";
        let list = sqlx::query_as(list)
            .bind(user)
            .bind(kind.stored())
            .bind(numbers);
        Ok(list.fetch_all(&mut *self.0).await?)
    }
}
