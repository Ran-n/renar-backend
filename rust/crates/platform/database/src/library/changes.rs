/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:09:55.218594
+ Revised: 	2026/12/25 17:09:55.218594
*/

//! Writing what an owner changed about an entry.

use chrono::{DateTime, Utc};
use renar_model_library::Status;
use renar_model_titles::Edition;

use super::Entry;
use crate::{Failure, Result, Work};

/// What an entry holds that a change may write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Kept {
    /// The owner's link.
    pub url: Option<String>,
    /// Where they are with it.
    pub status: Status,
    /// Their notes.
    pub notes: Option<String>,
    /// The season they are in.
    pub current_season: Option<i32>,
    /// The episode they saw last.
    pub current_episode: Option<i32>,
    /// How many they saw.
    pub episodes_watched: i32,
    /// How many pages they read.
    pub pages_read: i32,
    /// The pages of their copy.
    pub edition_pages: Option<i32>,
    /// Their edition; only [`Work::choose_edition`] changes it.
    pub edition_id: Option<i32>,
    /// Whether it is a favourite.
    pub is_favorite: bool,
}

impl Kept {
    /// What an entry holds now.
    #[must_use]
    pub fn of(entry: &Entry) -> Self {
        Self {
            url: entry.url.clone(),
            status: entry.status,
            notes: entry.notes.clone(),
            current_season: entry.current_season,
            current_episode: entry.current_episode,
            episodes_watched: entry.episodes_watched,
            pages_read: entry.pages_read,
            edition_pages: entry.edition_pages,
            edition_id: entry.edition_id,
            is_favorite: entry.is_favorite,
        }
    }
}

/// Which of an owner's two pictures of a title.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    /// In place of the poster.
    Poster,
    /// In place of the backdrop.
    Backdrop,
}

impl Work {
    /// Writes an entry's fields. Its date of change moves only if something did.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn save_entry(&mut self, before: &Entry, kept: &Kept) -> Result<()> {
        if Kept::of(before) == *kept {
            return Ok(());
        }
        let save = "UPDATE media_items SET url = $2, status = $3::watchstatus, notes = $4,
                current_season = $5, current_episode = $6, episodes_watched = $7,
                pages_read = $8, edition_pages = $9, is_favorite = $10, updated_at = $11
            WHERE id = $1";
        let save = sqlx::query(save)
            .bind(before.id)
            .bind(&kept.url)
            .bind(kept.status.name())
            .bind(&kept.notes)
            .bind(kept.current_season)
            .bind(kept.current_episode)
            .bind(kept.episodes_watched)
            .bind(kept.pages_read)
            .bind(kept.edition_pages)
            .bind(kept.is_favorite)
            .bind(Utc::now());
        save.execute(&mut *self.0).await?;
        Ok(())
    }

    /// Gives an entry of a book its edition, which is stored first; none with how that came to
    /// be.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn choose_edition(
        &mut self,
        entry: i32,
        (title, (edition, source)): (i32, (Option<Edition>, &'static str)),
    ) -> Result<()> {
        let stored = match &edition {
            Some(edition) => Some(self.store_edition(title, edition).await?.id),
            None => None,
        };
        let choose = "UPDATE media_items SET edition_id = $2,
                edition_source = $3::editionsource, updated_at = $4
            WHERE id = $1 AND (edition_id, edition_source)
                IS DISTINCT FROM ($2, $3::editionsource)";
        let choose = sqlx::query(choose)
            .bind(entry)
            .bind(stored)
            .bind(source)
            .bind(Utc::now());
        choose.execute(&mut *self.0).await?;
        Ok(())
    }

    /// Moves an entry to another title. False when its owner has one of that title already,
    /// which ends the transaction's use.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn move_entry(&mut self, entry: i32, title: i32) -> Result<bool> {
        let moved = "UPDATE media_items SET title_id = $2, updated_at = $3 WHERE id = $1";
        let moved = sqlx::query(moved).bind(entry).bind(title).bind(Utc::now());
        match moved.execute(&mut *self.0).await.map_err(Failure::from) {
            Ok(_) => Ok(true),
            Err(failure) if failure.is_duplicate_of(&["uq_user_title"]) => Ok(false),
            Err(failure) => Err(failure),
        }
    }

    /// Sets when an entry was last watched.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn stamp_now(&mut self, entry: i32, now: DateTime<Utc>) -> Result<()> {
        let stamp = "UPDATE media_items SET last_watched_at = $2, updated_at = $2 WHERE id = $1";
        let stamp = sqlx::query(stamp).bind(entry).bind(now);
        stamp.execute(&mut *self.0).await?;
        Ok(())
    }

    /// Takes the grade off an entry, not off its watches.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn clear_rating(&mut self, entry: i32) -> Result<()> {
        let clear = "UPDATE media_items SET rating = NULL, updated_at = $2
            WHERE id = $1 AND rating IS NOT NULL";
        let clear = sqlx::query(clear).bind(entry).bind(Utc::now());
        clear.execute(&mut *self.0).await?;
        Ok(())
    }

    /// Moves an event to another moment, its source left as it was.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn move_event(
        &mut self,
        event: i32,
        (at, utc_offset): (DateTime<Utc>, Option<i32>),
    ) -> Result<()> {
        let moved = "UPDATE watch_events SET watched_at = $2, utc_offset_minutes = $3
            WHERE id = $1";
        let moved = sqlx::query(moved).bind(event).bind(at).bind(utc_offset);
        moved.execute(&mut *self.0).await?;
        Ok(())
    }

    /// Takes away every time the title was watched as a whole.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn delete_whole_events(&mut self, entry: i32) -> Result<()> {
        let delete = "DELETE FROM watch_events
            WHERE media_item_id = $1 AND season IS NULL AND episode IS NULL";
        let delete = sqlx::query(delete).bind(entry);
        delete.execute(&mut *self.0).await?;
        Ok(())
    }

    /// Hangs one of an owner's pictures up, or takes it down with none. Gives the one that was
    /// there, if it is gone from the entry now.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn set_entry_picture(
        &mut self,
        entry: &Entry,
        (slot, picture): (Slot, Option<i32>),
    ) -> Result<Option<i32>> {
        let (find, set) = match slot {
            Slot::Poster => (
                "SELECT custom_poster_image_id FROM media_items WHERE id = $1",
                "UPDATE media_items SET custom_poster_image_id = $2, updated_at = $3
                    WHERE id = $1 AND custom_poster_image_id IS DISTINCT FROM $2",
            ),
            Slot::Backdrop => (
                "SELECT custom_backdrop_image_id FROM media_items WHERE id = $1",
                "UPDATE media_items SET custom_backdrop_image_id = $2, updated_at = $3
                    WHERE id = $1 AND custom_backdrop_image_id IS DISTINCT FROM $2",
            ),
        };
        let find = sqlx::query_scalar(find).bind(entry.id);
        let before: Option<i32> = find.fetch_optional(&mut *self.0).await?.flatten();
        let set = sqlx::query(set)
            .bind(entry.id)
            .bind(picture)
            .bind(Utc::now());
        set.execute(&mut *self.0).await?;
        Ok(before.filter(|before| picture != Some(*before)))
    }
}
