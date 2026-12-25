/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:07:07.458689
+ Revised: 	2026/12/25 17:07:07.458689
*/

//! The pictures someone put in place of episodes'.

use sqlx::FromRow;

use crate::{Result, Work};

/// A picture someone put in place of an episode's.
#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct Still {
    /// The season.
    pub season: i32,
    /// The episode.
    pub episode: i32,
    /// The hash that names its file.
    pub hash: String,
    /// Where it was fetched from.
    pub source: Option<String>,
}

impl Work {
    /// The custom pictures of an entry's episodes.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn stills(&mut self, entry: i32) -> Result<Vec<Still>> {
        let list = "SELECT season, episode, hash, source_url AS source FROM episode_custom_stills
            JOIN images ON images.id = still_image_id WHERE media_item_id = $1";
        let list = sqlx::query_as(list).bind(entry);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    /// Hangs a picture up in place of an episode's. Gives the one it takes down.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn set_still(
        &mut self,
        entry: i32,
        ((season, episode), picture): ((i32, i32), i32),
    ) -> Result<Option<i32>> {
        let before = self.clear_still(entry, (season, episode)).await?;
        let set = "INSERT INTO episode_custom_stills
                (media_item_id, season, episode, still_image_id) VALUES ($1, $2, $3, $4)";
        let set = sqlx::query(set)
            .bind(entry)
            .bind(season)
            .bind(episode)
            .bind(picture);
        set.execute(&mut *self.0).await?;
        Ok(before.filter(|before| *before != picture))
    }

    /// Takes an episode's custom picture down, and gives it.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn clear_still(
        &mut self,
        entry: i32,
        (season, episode): (i32, i32),
    ) -> Result<Option<i32>> {
        let clear = "DELETE FROM episode_custom_stills
            WHERE media_item_id = $1 AND season = $2 AND episode = $3 RETURNING still_image_id";
        let clear = sqlx::query_scalar(clear)
            .bind(entry)
            .bind(season)
            .bind(episode);
        Ok(clear.fetch_optional(&mut *self.0).await?)
    }
}
