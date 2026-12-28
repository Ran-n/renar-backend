/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:30:31.581086
+ Revised: 	2026/12/28 13:19:18.234969
*/

//! Books that still wait for something of a catalogue: an edition, or links that are a month old.

use chrono::{DateTime, Utc};
use sqlx::FromRow;

use crate::{Result, Work};

/// An entry of a book whose edition nobody tried to find.
#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct WaitingBook {
    /// The entry.
    pub entry: i32,
    /// Its title.
    pub title: i32,
    /// The title's id at the book catalogue.
    pub work_id: String,
    /// The reader's language.
    pub language: String,
    /// The edition that an import named while the catalogue was away.
    pub wanted: Option<String>,
}

impl Work {
    /// The entries that wait for an edition, the oldest first, and after them those that were put off, the
    /// longest ago first. A trigger keeps the list of them.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn waiting_books(&mut self, most: i64) -> Result<Vec<WaitingBook>> {
        let list = "SELECT media_items.id AS entry, title_id AS title,
                openlibrary_work_id AS work_id, users.language, wanted_edition_id AS wanted
            FROM unguessed_books JOIN media_items ON media_items.id = media_item_id
                JOIN titles ON titles.id = title_id JOIN users ON users.id = user_id
            WHERE openlibrary_work_id IS NOT NULL
            ORDER BY tried_at NULLS FIRST, media_item_id LIMIT $1";
        let list = sqlx::query_as(list).bind(most);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    /// Puts an entry that waits for its edition behind all the others.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn put_off_book(&mut self, entry: i32) -> Result<()> {
        let put_off = "UPDATE unguessed_books SET tried_at = $2 WHERE media_item_id = $1";
        let put_off = sqlx::query(put_off).bind(entry).bind(Utc::now());
        put_off.execute(&mut *self.0).await?;
        Ok(())
    }

    /// Gives an entry its edition, or notes that none was found. One whose reader chose meanwhile
    /// is left alone.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn settle_edition(
        &mut self,
        entry: i32,
        (edition, source): (Option<i32>, &str),
    ) -> Result<()> {
        let give = "UPDATE media_items
            SET edition_id = $2, edition_source = $3::editionsource, updated_at = $4
            WHERE id = $1 AND edition_id IS NULL AND edition_source IS NULL";
        let give = sqlx::query(give)
            .bind(entry)
            .bind(edition)
            .bind(source)
            .bind(Utc::now());
        give.execute(&mut *self.0).await?;
        Ok(())
    }

    /// The titles whose links were last asked for before a moment, the longest ago first. One that
    /// was never asked about waits for its first reader.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn old_links(&mut self, before: DateTime<Utc>, most: i64) -> Result<Vec<i32>> {
        let list = "SELECT id FROM titles WHERE adaptations_checked_at < $1
            ORDER BY adaptations_checked_at LIMIT $2";
        let list = sqlx::query_scalar(list).bind(before).bind(most);
        Ok(list.fetch_all(&mut *self.0).await?)
    }
}
