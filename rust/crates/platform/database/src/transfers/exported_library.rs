/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:34:01.803837
+ Revised: 	2026/12/25 19:45:14.082731
*/

//! What an export says of an account's library, read a part of it at a time.

use chrono::{DateTime, Utc};
use sqlx::FromRow;

use super::exported_social::title_name;
use super::{NamedPicture, TitleName};
use crate::library::Still;
use crate::{Result, Work};

/// An entry.
#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct ExportedEntry {
    /// Its number.
    pub id: i32,
    /// Its title's.
    pub title_id: i32,
    /// Its title.
    #[sqlx(flatten)]
    pub title: TitleName,
    /// Its title in its own language.
    pub original_title: Option<String>,
    /// Where its owner is with it.
    pub status: String,
    /// The grade.
    pub rating: Option<i32>,
    /// The notes.
    pub notes: Option<String>,
    /// The link.
    pub url: Option<String>,
    /// Whether it is a favourite.
    pub is_favorite: bool,
    /// The season its owner is in.
    pub current_season: Option<i32>,
    /// The episode they saw last.
    pub current_episode: Option<i32>,
    /// How many they saw.
    pub episodes_watched: i32,
    /// A book's pages.
    pub page_count: Option<i32>,
    /// How many of them they read.
    pub pages_read: i32,
    /// The pages of their copy.
    pub edition_pages: Option<i32>,
    /// The id of their edition at the book catalogue, or of the one they wait for.
    pub edition: Option<String>,
    /// The ISBN of their edition.
    pub edition_isbn: Option<String>,
    /// How it was chosen.
    pub edition_source: Option<String>,
    poster_hash: Option<String>,
    poster_source: Option<String>,
    backdrop_hash: Option<String>,
    backdrop_source: Option<String>,
    /// When it was added.
    pub created_at: DateTime<Utc>,
    /// When it was last changed.
    pub updated_at: DateTime<Utc>,
    /// When any of it was last watched.
    pub last_watched_at: Option<DateTime<Utc>>,
}

impl ExportedEntry {
    /// The picture in place of the poster.
    #[must_use]
    pub fn poster(&self) -> Option<NamedPicture> {
        NamedPicture::of(self.poster_hash.clone(), self.poster_source.clone())
    }

    /// The one in place of the backdrop.
    #[must_use]
    pub fn backdrop(&self) -> Option<NamedPicture> {
        NamedPicture::of(self.backdrop_hash.clone(), self.backdrop_source.clone())
    }
}

/// Something that belongs to an entry.
#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct OfEntry<T> {
    /// The entry.
    pub entry_id: i32,
    /// What it is.
    #[sqlx(flatten)]
    pub what: T,
}

/// A watch, of an episode or of a whole title.
#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct ExportedWatch {
    /// The season.
    pub season: Option<i32>,
    /// The episode.
    pub episode: Option<i32>,
    /// The grade it got.
    pub rating: Option<i32>,
    /// When.
    pub watched_at: DateTime<Utc>,
    /// Whether it was the first one, for an event.
    pub is_first: bool,
    /// How far the clock there was from UTC, in minutes.
    pub utc_offset_minutes: Option<i32>,
    /// Where its date comes from.
    pub date_origin: Option<String>,
    /// What it was watched on.
    pub screen: Option<String>,
    /// The service it came from.
    pub provider_id: Option<i32>,
    /// That service's name.
    pub provider_name: Option<String>,
}

/// A status an entry had.
#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct ExportedStatus {
    /// Which.
    pub status: String,
    /// Since when.
    pub changed_at: Option<DateTime<Utc>>,
}

/// Who wrote a book.
#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct ExportedAuthor {
    /// Their id at the book catalogue.
    pub author_id: Option<String>,
    /// Their name.
    pub name: String,
}

impl Work {
    /// Entries of an account after the one with this number, in order.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn exported_entries(
        &mut self,
        user: i32,
        (after, limit): (i32, i64),
    ) -> Result<Vec<ExportedEntry>> {
        let list = concat!(
            "SELECT media_items.id, media_items.title_id, ",
            title_name!(),
            ", titles.original_title, media_items.status::text AS status, media_items.rating,
            media_items.notes, media_items.url, media_items.is_favorite,
            media_items.current_season, media_items.current_episode, media_items.episodes_watched,
            titles.page_count,
            media_items.pages_read, media_items.edition_pages,
            coalesce(editions.openlibrary_edition_id, nullif(wanted_edition_id, '')) AS edition,
            editions.isbn_13 AS edition_isbn, media_items.edition_source::text AS edition_source,
            poster.hash AS poster_hash, poster.source_url AS poster_source,
            backdrop.hash AS backdrop_hash, backdrop.source_url AS backdrop_source,
            media_items.created_at, media_items.updated_at, media_items.last_watched_at
            FROM media_items JOIN titles ON titles.id = media_items.title_id
            LEFT JOIN editions ON editions.id = edition_id
            LEFT JOIN images AS poster ON poster.id = custom_poster_image_id
            LEFT JOIN images AS backdrop ON backdrop.id = custom_backdrop_image_id
            WHERE user_id = $1 AND media_items.id > $2 ORDER BY media_items.id LIMIT $3"
        );
        let list = sqlx::query_as(list).bind(user).bind(after).bind(limit);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    /// The episodes these entries have as watched.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn exported_episodes(
        &mut self,
        entries: &[i32],
    ) -> Result<Vec<OfEntry<ExportedWatch>>> {
        let list = "SELECT media_item_id AS entry_id, season, episode, rating, watched_at,
                false AS is_first, utc_offset_minutes::int AS utc_offset_minutes,
                date_origin::text AS date_origin, screen::text AS screen, provider_id,
                streaming_providers.name AS provider_name
            FROM episode_watches LEFT JOIN streaming_providers
                ON streaming_providers.id = provider_id
            WHERE media_item_id = ANY($1) ORDER BY episode_watches.id";
        let list = sqlx::query_as(list).bind(entries);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    /// Every time these entries were watched.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn exported_events(
        &mut self,
        entries: &[i32],
    ) -> Result<Vec<OfEntry<ExportedWatch>>> {
        let list = "SELECT media_item_id AS entry_id, season, episode, rating, watched_at,
                is_initial IS TRUE AS is_first, utc_offset_minutes::int AS utc_offset_minutes,
                date_origin::text AS date_origin, screen::text AS screen, provider_id,
                streaming_providers.name AS provider_name
            FROM watch_events LEFT JOIN streaming_providers
                ON streaming_providers.id = provider_id
            WHERE media_item_id = ANY($1) ORDER BY watch_events.id";
        let list = sqlx::query_as(list).bind(entries);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    /// The grades of seasons: the entry, the season and the grade.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn exported_season_ratings(
        &mut self,
        entries: &[i32],
    ) -> Result<Vec<(i32, i32, i32)>> {
        let list = "SELECT media_item_id, season, rating FROM season_ratings
            WHERE media_item_id = ANY($1) ORDER BY id";
        let list = sqlx::query_as(list).bind(entries);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    /// The statuses these entries had, the newest first.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn exported_statuses(
        &mut self,
        entries: &[i32],
    ) -> Result<Vec<OfEntry<ExportedStatus>>> {
        let list = "SELECT media_item_id AS entry_id, status::text AS status, changed_at
            FROM status_changes WHERE media_item_id = ANY($1) ORDER BY id DESC";
        let list = sqlx::query_as(list).bind(entries);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    /// The pictures in place of these entries' episodes'.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn exported_stills(&mut self, entries: &[i32]) -> Result<Vec<OfEntry<Still>>> {
        let list = "SELECT media_item_id AS entry_id, season, episode, hash, source_url AS source
            FROM episode_custom_stills JOIN images ON images.id = still_image_id
            WHERE media_item_id = ANY($1) ORDER BY episode_custom_stills.id";
        let list = sqlx::query_as(list).bind(entries);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    /// Who wrote these titles, in order: `entry_id` is the title's number here.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn exported_authors(
        &mut self,
        titles: &[i32],
    ) -> Result<Vec<OfEntry<ExportedAuthor>>> {
        let list = "SELECT title_id AS entry_id, openlibrary_author_id AS author_id, name
            FROM title_authors JOIN authors ON authors.id = author_id
            WHERE title_id = ANY($1) ORDER BY title_id, position";
        let list = sqlx::query_as(list).bind(titles);
        Ok(list.fetch_all(&mut *self.0).await?)
    }
}
