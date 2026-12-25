/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:34:01.933414
+ Revised: 	2026/12/25 19:45:14.200559
*/

//! Which places for a picture an account has free.

use sqlx::FromRow;

use crate::{Result, Work};

/// Which pictures an account has of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, FromRow)]
pub struct OwnPictures {
    /// The small one beside its name.
    pub avatar: bool,
    /// The banner.
    pub background: bool,
}

/// Which pictures an entry has in place of its title's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, FromRow)]
pub struct EntryPictures {
    /// The entry.
    pub entry_id: i32,
    /// In place of the poster.
    pub poster: bool,
    /// In place of the backdrop.
    pub backdrop: bool,
}

impl Work {
    /// Which pictures an account has, which nobody else changes until this transaction ends. None
    /// when it is gone.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn hold_own_pictures(&mut self, user: i32) -> Result<Option<OwnPictures>> {
        let hold = "SELECT avatar_id IS NOT NULL AS avatar, background_id IS NOT NULL AS background
            FROM users WHERE id = $1 FOR NO KEY UPDATE";
        let hold = sqlx::query_as(hold).bind(user);
        Ok(hold.fetch_optional(&mut *self.0).await?)
    }

    /// Which pictures these entries have.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn entry_pictures(&mut self, entries: &[i32]) -> Result<Vec<EntryPictures>> {
        let list = "SELECT id AS entry_id, custom_poster_image_id IS NOT NULL AS poster,
                custom_backdrop_image_id IS NOT NULL AS backdrop
            FROM media_items WHERE id = ANY($1)";
        let list = sqlx::query_as(list).bind(entries);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    /// The episodes that have a picture of their owner's: the entry, the season and the episode.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn pictured_episodes(&mut self, entries: &[i32]) -> Result<Vec<(i32, i32, i32)>> {
        let list = "SELECT media_item_id, season, episode FROM episode_custom_stills
            WHERE media_item_id = ANY($1)";
        let list = sqlx::query_as(list).bind(entries);
        Ok(list.fetch_all(&mut *self.0).await?)
    }
}
