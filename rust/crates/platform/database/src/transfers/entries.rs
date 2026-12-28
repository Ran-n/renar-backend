/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:34:01.695408
+ Revised: 	2026/12/28 13:19:18.187942
*/

//! Library entries as an export has them.

use chrono::{DateTime, Utc};
use renar_model_titles::{Kind, title_key};
use sqlx::FromRow;

use crate::library::NewEntry;
use crate::{Result, Work};

/// An entry of an account, by everything a row of a file may name it by.
#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct Indexed {
    /// The entry.
    pub entry_id: i32,
    /// Its title.
    pub title_id: i32,
    /// What that is.
    #[sqlx(try_from = "String")]
    pub kind: Kind,
    /// Its number at the film catalogue.
    pub tmdb_id: Option<i32>,
    /// Its number at `TheTVDB`.
    pub tvdb_id: Option<i32>,
    /// Its id at the book catalogue.
    pub work_id: Option<String>,
    /// Its name.
    pub title: String,
    /// The year it came out.
    pub year: Option<i32>,
    title_key: Option<String>,
}

impl Indexed {
    /// The form of its name that differences of case and accents don't change.
    #[must_use]
    pub fn key(&self) -> String {
        let made = || title_key(&self.title);
        self.title_key
            .clone()
            .filter(|key| !key.is_empty())
            .unwrap_or_else(made)
    }
}

/// What a file says of an entry beside what the app itself would.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Restored {
    /// The grade.
    pub rating: Option<i32>,
    /// When it was added.
    pub added_at: Option<DateTime<Utc>>,
}

macro_rules! indexed {
    ($filter:literal) => {
        concat!(
            "SELECT media_items.id AS entry_id, titles.id AS title_id,
                titles.media_type::text AS kind, titles.tmdb_id, titles.tvdb_id,
                titles.openlibrary_work_id AS work_id, titles.title, titles.year, titles.title_key
            FROM media_items JOIN titles ON titles.id = title_id WHERE user_id = $1 ",
            $filter
        )
    };
}

impl Work {
    /// Every entry of an account, by its names.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn library_index(&mut self, user: i32) -> Result<Vec<Indexed>> {
        let list = sqlx::query_as(indexed!("ORDER BY media_items.id")).bind(user);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    /// Makes an entry with the grade and the date a file gives it. None when the account has one
    /// of that title already.
    ///
    /// # Errors
    ///
    /// When the database fails, or the account or the title is gone.
    pub async fn restore_entry(
        &mut self,
        new: &NewEntry,
        restored: &Restored,
    ) -> Result<Option<i32>> {
        let Some(entry) = self.add_entry(new).await? else {
            return Ok(None);
        };
        let date = "UPDATE media_items SET rating = $2, created_at = coalesce($3, created_at)
            WHERE id = $1";
        let date = sqlx::query(date).bind(entry).bind(restored.rating);
        let date = date.bind(restored.added_at);
        date.execute(&mut *self.0).await?;
        Ok(Some(entry))
    }

    /// Grades an entry that has no grade. Whether it had none.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn fill_rating(&mut self, entry: i32, rating: i32) -> Result<bool> {
        let fill = "UPDATE media_items SET rating = $2, updated_at = $3
            WHERE id = $1 AND rating IS NULL";
        let fill = sqlx::query(fill).bind(entry).bind(rating).bind(Utc::now());
        Ok(fill.execute(&mut *self.0).await?.rows_affected() > 0)
    }

    /// Gives an entry an edition of its book that is stored here. False when there is none such.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn give_stored_edition(
        &mut self,
        entry: i32,
        (edition, source): (&str, &str),
    ) -> Result<bool> {
        let give = "UPDATE media_items SET edition_id = editions.id,
                edition_source = $3::editionsource, updated_at = $4
            FROM editions WHERE media_items.id = $1 AND openlibrary_edition_id = $2
                AND editions.title_id = media_items.title_id";
        let give = sqlx::query(give).bind(entry).bind(edition).bind(source);
        let given = give.bind(Utc::now()).execute(&mut *self.0).await?;
        Ok(given.rows_affected() > 0)
    }

    /// Has an entry wait for an edition the book catalogue couldn't be asked about. Whether it
    /// didn't already.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn wait_for_edition(&mut self, entry: i32, edition: &str) -> Result<bool> {
        let wait = "UPDATE media_items SET wanted_edition_id = $2, updated_at = $3
            WHERE id = $1 AND wanted_edition_id IS DISTINCT FROM $2";
        let wait = sqlx::query(wait).bind(entry).bind(edition).bind(Utc::now());
        Ok(wait.execute(&mut *self.0).await?.rows_affected() > 0)
    }
}
