/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:05.974496
+ Revised: 	2026/12/25 17:55:30.219855
*/

//! An entry: what someone keeps about one title.

use chrono::{DateTime, Utc};
use renar_model_library::Status;
use sqlx::FromRow;

use crate::titles::Title;
use crate::{Result, Work};

/// An entry with its title.
#[derive(Debug, Clone, FromRow)]
pub struct Entry {
    /// Its number.
    #[sqlx(rename = "entry_id")]
    pub id: i32,
    /// Whose it is.
    pub user_id: i32,
    /// The title.
    #[sqlx(flatten)]
    pub title: Title,
    /// Where they are with it.
    #[sqlx(try_from = "String")]
    pub status: Status,
    /// Their grade.
    pub rating: Option<i32>,
    /// Their notes, for nobody else.
    pub notes: Option<String>,
    /// Their own link to it, for nobody else.
    pub url: Option<String>,
    /// The season they are in.
    pub current_season: Option<i32>,
    /// The episode they saw last.
    pub current_episode: Option<i32>,
    /// How many they saw.
    pub episodes_watched: i32,
    /// How many pages of a book they read.
    pub pages_read: i32,
    /// The pages of their own copy, as they say.
    pub edition_pages: Option<i32>,
    /// Their edition of a book.
    pub edition_id: Option<i32>,
    /// How that was chosen: `guess`, `picked` or `isbn`.
    pub edition_source: Option<String>,
    /// Whether it is a favourite.
    pub is_favorite: bool,
    /// When it was made.
    pub created_at: DateTime<Utc>,
    /// When it was last changed.
    pub updated_at: DateTime<Utc>,
    /// When they last watched or read any of it.
    pub last_watched_at: Option<DateTime<Utc>>,
    /// The hash of the picture they put in place of the poster.
    pub poster_hash: Option<String>,
    /// Where that was fetched from.
    pub poster_source: Option<String>,
    /// The hash of the one in place of the backdrop.
    pub backdrop_hash: Option<String>,
    /// Where that was fetched from.
    pub backdrop_source: Option<String>,
}

/// An entry with its title, up to its conditions. The entry's table goes by its own name.
macro_rules! select_entries {
    () => {
        concat!(
            "SELECT ",
            $crate::titles::title_columns!(),
            ", media_items.id AS entry_id, media_items.user_id, media_items.status::text AS status,
            media_items.rating, media_items.notes, media_items.url, media_items.current_season,
            media_items.current_episode, media_items.episodes_watched, media_items.pages_read,
            media_items.edition_pages, media_items.edition_id,
            media_items.edition_source::text AS edition_source, media_items.is_favorite,
            media_items.created_at, media_items.updated_at, media_items.last_watched_at,
            own_poster.hash AS poster_hash, own_poster.source_url AS poster_source,
            own_backdrop.hash AS backdrop_hash, own_backdrop.source_url AS backdrop_source
            FROM media_items JOIN titles ON titles.id = media_items.title_id
            LEFT JOIN images AS own_poster ON own_poster.id = custom_poster_image_id
            LEFT JOIN images AS own_backdrop ON own_backdrop.id = custom_backdrop_image_id "
        )
    };
}
pub(crate) use select_entries;

/// An entry to be made.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NewEntry {
    /// Whose it is.
    pub user_id: i32,
    /// Its title.
    pub title_id: i32,
    /// Where they are with it.
    pub status: Status,
    /// Their link to it.
    pub url: Option<String>,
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
    /// Their edition.
    pub edition_id: Option<i32>,
    /// How that was chosen.
    pub edition_source: Option<&'static str>,
    /// Whether it is a favourite.
    pub is_favorite: bool,
    /// When they last watched any of it.
    pub last_watched_at: Option<DateTime<Utc>>,
}

impl Work {
    /// An entry by its number, as a request gave it: the database refuses one no entry
    /// could have, which is answered as a value that doesn't fit.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn entry(&mut self, id: i64) -> Result<Option<Entry>> {
        let find = concat!(
            select_entries!(),
            "WHERE media_items.id = $1::bigint::integer"
        );
        let find = sqlx::query_as(find).bind(id);
        Ok(find.fetch_optional(&mut *self.0).await?)
    }

    /// The same, and nobody else changes it until this transaction ends. Whoever changes what
    /// someone watched takes it first: of two quick taps the second then sees what the first did.
    /// Take it once every catalogue has answered.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn lock_entry(&mut self, id: i32) -> Result<Option<Entry>> {
        let lock = sqlx::query("SELECT id FROM media_items WHERE id = $1 FOR UPDATE").bind(id);
        lock.execute(&mut *self.0).await?;
        self.entry(id.into()).await
    }

    /// The number of someone's entry of a title.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn entry_of(&mut self, user: i32, title: i32) -> Result<Option<i32>> {
        let find = "SELECT id FROM media_items WHERE user_id = $1 AND title_id = $2";
        let find = sqlx::query_scalar(find).bind(user).bind(title);
        Ok(find.fetch_optional(&mut *self.0).await?)
    }

    /// Makes an entry. It notes how many others have the title at that moment and how many voted on
    /// it, which nobody could tell later. The caller holds the title ([`Work::lock_title`]), so two
    /// people who add it at once count each other. None when they have it already.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn add_entry(&mut self, new: &NewEntry) -> Result<Option<i32>> {
        let add = "INSERT INTO media_items (user_id, title_id, status, url, notes, current_season,
                current_episode, episodes_watched, pages_read, edition_pages, edition_id,
                edition_source, is_favorite, last_watched_at, created_at, updated_at,
                renar_trackers_at_add, tmdb_votes_at_add)
            SELECT $1, $2, $3::watchstatus, $4, $5, $6, $7, $8, $9, $10, $11, $12::editionsource,
                $13, $14, $15, $15,
                (SELECT count(*) FROM media_items WHERE title_id = $2 AND user_id <> $1),
                (SELECT tmdb_vote_count FROM titles WHERE id = $2)
            ON CONFLICT ON CONSTRAINT uq_user_title DO NOTHING RETURNING id";
        let add = sqlx::query_scalar(add)
            .bind(new.user_id)
            .bind(new.title_id)
            .bind(new.status.name())
            .bind(&new.url)
            .bind(&new.notes)
            .bind(new.current_season)
            .bind(new.current_episode)
            .bind(new.episodes_watched)
            .bind(new.pages_read)
            .bind(new.edition_pages)
            .bind(new.edition_id)
            .bind(new.edition_source)
            .bind(new.is_favorite)
            .bind(new.last_watched_at)
            .bind(Utc::now());
        Ok(add.fetch_optional(&mut *self.0).await?)
    }
}
