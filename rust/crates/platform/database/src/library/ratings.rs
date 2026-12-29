/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:09:55.828003
+ Revised: 	2026/12/29 19:45:26.688310
*/

//! The sums of everyone's grades, which triggers keep, and the keys of a library.

use renar_model_library::Status;
use renar_model_titles::Kind;
use sqlx::FromRow;

use super::out::is_unaired;
use crate::{Result, Work};

/// The grades of one title or episode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, FromRow)]
pub struct Grades {
    /// The title.
    pub title_id: i32,
    /// Their sum.
    pub sum: i64,
    /// How many.
    pub count: i32,
}

/// The grades of one episode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, FromRow)]
pub struct EpisodeGrades {
    /// Its season.
    pub season: i32,
    /// Its number there.
    pub episode: i32,
    /// Its grades.
    #[sqlx(flatten)]
    pub grades: Grades,
}

/// What tells whether a title is in someone's library, and how far they are with it.
#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct LibraryKey {
    /// The title.
    pub title_id: i32,
    /// What it is.
    #[sqlx(try_from = "String")]
    pub kind: Kind,
    /// Its name.
    pub title: String,
    /// The owner's link to it.
    pub url: Option<String>,
    /// The entry.
    pub entry_id: i32,
    /// Where they are with it.
    #[sqlx(try_from = "String")]
    pub status: Status,
    /// How many pages of a book they read.
    pub pages_read: i32,
    /// The pages of their copy: as they say, else as its edition says, else the book's.
    pub pages_total: Option<i32>,
}

impl Work {
    /// The sums of these titles.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn title_grades(&mut self, titles: &[i32]) -> Result<Vec<Grades>> {
        let list = "SELECT id AS title_id, rating_sum::bigint AS sum, rating_count AS count
            FROM titles WHERE id = ANY($1)";
        let list = sqlx::query_as(list).bind(titles);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    /// The sums of a series' episodes that anyone ever graded, by season and number. Those of one
    /// that hasn't aired are told once it has: until then they would say that somebody saw it.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn episode_grades(&mut self, title: i32) -> Result<Vec<EpisodeGrades>> {
        let list = concat!(
            "SELECT season, episode, title_id, rating_sum::bigint AS sum, rating_count AS count
            FROM episode_rating_aggregates AS graded WHERE title_id = $1 AND NOT ",
            is_unaired!("graded.title_id", "graded.season", "graded.episode"),
            " ORDER BY season, episode"
        );
        let list = sqlx::query_as(list).bind(title);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    /// Each of these numbers with the number of the title it names today. One that names none is
    /// left out.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn surviving_titles(&mut self, ids: &[i32]) -> Result<Vec<(i32, i32)>> {
        let list =
            "SELECT asked, coalesce(titles.id, new_id) FROM unnest($1::int[]) AS given (asked)
            LEFT JOIN titles ON titles.id = asked
            LEFT JOIN title_redirects ON old_id = asked
            WHERE titles.id IS NOT NULL OR new_id IS NOT NULL";
        let list = sqlx::query_as(list).bind(ids);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    /// Every entry of someone's library by what tells its title.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn library_keys(&mut self, user: i32) -> Result<Vec<LibraryKey>> {
        let list = "SELECT titles.id AS title_id, titles.media_type::text AS kind, titles.title,
                media_items.url, media_items.id AS entry_id, media_items.status::text AS status,
                media_items.pages_read,
                coalesce(edition_pages, editions.page_count, titles.page_count) AS pages_total
            FROM titles JOIN media_items ON media_items.title_id = titles.id
            LEFT JOIN editions ON editions.id = media_items.edition_id
            WHERE media_items.user_id = $1";
        let list = sqlx::query_as(list).bind(user);
        Ok(list.fetch_all(&mut *self.0).await?)
    }
}
