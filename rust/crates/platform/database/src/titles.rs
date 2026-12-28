/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:06.620752
+ Revised: 	2026/12/28 04:41:28.274247
*/

//! Titles: the films, series and books everyone shares, and what is known of them.
//!
//! A title is told apart by its number at a catalogue, or by its name when it has none. Whoever
//! adds something that points at a title locks it first ([`Work::lock_title`]): the cleanup of
//! titles nobody uses takes the same lock, so none goes away under a new reference.

mod cache;
mod claim;
mod editions;
mod episodes;
mod facts;
mod links;
mod local;
mod merge;
mod own;
mod parts;
mod people;
mod seen;
mod services;
mod spec;

use chrono::{DateTime, NaiveDate, Utc};
use renar_model_titles::{Kind, title_key};
use sqlx::FromRow;

pub use cache::{CacheSlot, NO_SEASON, Stored};
pub use claim::{Adopts, Fill};
pub use editions::StoredEdition;
pub use episodes::{NewEpisode, SeasonState};
pub use links::{Link, Linked};
pub use people::Role;
pub use seen::Seen;
pub use services::StreamingService;
pub use spec::TitleSpec;

use crate::{Result, Work};

/// A title.
#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct Title {
    /// Its number.
    pub id: i32,
    /// What it is.
    #[sqlx(try_from = "String")]
    pub kind: Kind,
    /// Its number at the film catalogue.
    pub tmdb_id: Option<i32>,
    /// Its number at `TheTVDB`.
    pub tvdb_id: Option<i32>,
    /// Its id at the book catalogue.
    pub work_id: Option<String>,
    /// Its item at Wikidata.
    pub wikidata_id: Option<String>,
    /// Its name.
    pub title: String,
    /// Its name in its own language.
    pub original_title: Option<String>,
    /// The year it came out.
    pub year: Option<i32>,
    /// Its poster, as [`renar_model_titles::stored_picture`] reads it.
    pub poster_url: Option<String>,
    /// Its backdrop.
    pub backdrop_url: Option<String>,
    /// How long it runs, or an episode of it.
    pub runtime_minutes: Option<i32>,
    /// How many episodes are announced.
    pub total_episodes: Option<i32>,
    /// How many seasons.
    pub total_seasons: Option<i32>,
    /// A book's pages.
    pub page_count: Option<i32>,
    /// What it is about.
    pub overview: Option<String>,
    /// Its motto.
    pub tagline: Option<String>,
    /// Whether a series goes on.
    pub show_status: Option<String>,
    /// The day a film came out.
    pub release_date: Option<NaiveDate>,
    /// How many voted on it at the film catalogue.
    pub tmdb_vote_count: Option<i32>,
    /// When Wikidata was last asked about it.
    pub adaptations_checked_at: Option<DateTime<Utc>>,
}

/// The columns of a [`Title`], of the table called `titles`.
macro_rules! title_columns {
    () => {
        "titles.id, titles.media_type::text AS kind, titles.tmdb_id, titles.tvdb_id,
        titles.openlibrary_work_id AS work_id, titles.wikidata_id, titles.title,
        titles.original_title, titles.year, titles.poster_url, titles.backdrop_url,
        titles.runtime_minutes, titles.total_episodes, titles.total_seasons, titles.page_count,
        titles.overview, titles.tagline, titles.show_status, titles.release_date,
        titles.tmdb_vote_count, titles.adaptations_checked_at"
    };
}
pub(crate) use title_columns;

/// What tells a title apart from others of its kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Identity<'a> {
    /// Its number at the film catalogue.
    Tmdb(i32),
    /// Its number at `TheTVDB`.
    Tvdb(i32),
    /// Its id at the book catalogue.
    Work(&'a str),
    /// Its name, for one the film catalogue doesn't know.
    Name(&'a str),
}

impl Work {
    /// A title by its number.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn title(&mut self, id: i32) -> Result<Option<Title>> {
        let find = concat!("SELECT ", title_columns!(), " FROM titles WHERE id = $1");
        let find = sqlx::query_as(find).bind(id);
        Ok(find.fetch_optional(&mut *self.0).await?)
    }

    /// The title a number stands for today. One that was joined to another leads there.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn resolve_title(&mut self, id: i32) -> Result<Option<Title>> {
        if let Some(title) = self.title(id).await? {
            return Ok(Some(title));
        }
        let find = concat!(
            "SELECT ",
            title_columns!(),
            " FROM titles JOIN title_redirects ON new_id = titles.id WHERE old_id = $1"
        );
        let find = sqlx::query_as(find).bind(id);
        Ok(find.fetch_optional(&mut *self.0).await?)
    }

    /// The title with an identity, if anyone made it yet.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn find_title(&mut self, kind: Kind, by: Identity<'_>) -> Result<Option<Title>> {
        macro_rules! find {
            ($by:literal) => {
                concat!(
                    "SELECT ",
                    title_columns!(),
                    " FROM titles WHERE media_type = $1::mediatype AND ",
                    $by
                )
            };
        }
        let find = match by {
            Identity::Tmdb(id) => sqlx::query_as(find!("tmdb_id = $2"))
                .bind(kind.stored())
                .bind(id),
            Identity::Tvdb(id) => sqlx::query_as(find!("tvdb_id = $2"))
                .bind(kind.stored())
                .bind(id),
            Identity::Work(id) => sqlx::query_as(find!("openlibrary_work_id = $2"))
                .bind(kind.stored())
                .bind(id.to_owned()),
            Identity::Name(name) => sqlx::query_as(find!("tmdb_id IS NULL AND title_key = $2"))
                .bind(kind.stored())
                .bind(title_key(name)),
        };
        Ok(find.fetch_optional(&mut *self.0).await?)
    }

    /// Keeps a title from being cleaned up, and others that add to it waiting, until this
    /// transaction ends. None when it is gone already.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn lock_title(&mut self, id: i32) -> Result<Option<Title>> {
        let lock = concat!(
            "SELECT ",
            title_columns!(),
            " FROM titles WHERE id = $1 FOR NO KEY UPDATE"
        );
        let lock = sqlx::query_as(lock).bind(id);
        Ok(lock.fetch_optional(&mut *self.0).await?)
    }

    /// The same for several at once, by number, so that two who want the same ones never wait for each
    /// other.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn lock_titles(&mut self, ids: &[i32]) -> Result<()> {
        let lock = "SELECT FROM titles WHERE id = ANY($1) ORDER BY id FOR NO KEY UPDATE";
        sqlx::query(lock).bind(ids).execute(&mut *self.0).await?;
        Ok(())
    }
}
