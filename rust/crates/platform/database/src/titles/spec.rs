/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:08.162626
+ Revised: 	2026/12/26 03:16:38.350078
*/

//! Finding the title someone names, or making it.

use chrono::Utc;
use renar_model_titles::{Author, Kind, title_key};

use super::{Identity, Title};
use crate::{Failure, Result, Work};

/// How a title is named, and what to keep of it if it must be made.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TitleSpec {
    /// What it is.
    pub kind: Kind,
    /// Its number at the film catalogue. The first of the four that is there tells it apart.
    pub tmdb_id: Option<i32>,
    /// Its number at `TheTVDB`.
    pub tvdb_id: Option<i32>,
    /// Its id at the book catalogue.
    pub work_id: Option<String>,
    /// Its name.
    pub title: String,
    /// The year it came out.
    pub year: Option<i32>,
    /// Its poster.
    pub poster_url: Option<String>,
    /// How long it runs.
    pub runtime_minutes: Option<i32>,
    /// How many episodes it has.
    pub total_episodes: Option<i32>,
    /// A book's pages.
    pub page_count: Option<i32>,
    /// Its genres.
    pub genres: Vec<String>,
    /// Who wrote a book.
    pub authors: Vec<Author>,
}

impl TitleSpec {
    /// What tells it apart.
    #[must_use]
    pub fn identity(&self) -> Identity<'_> {
        if let Some(id) = self.tmdb_id {
            Identity::Tmdb(id)
        } else if let Some(id) = self.tvdb_id {
            Identity::Tvdb(id)
        } else if let Some(id) = &self.work_id {
            Identity::Work(id)
        } else {
            Identity::Name(&self.title)
        }
    }
}

impl Work {
    /// The title of a spec, locked. One found by its name may have been numbered, as another
    /// title even, while this waited for it: then nobody has the name any more.
    async fn find_and_lock(&mut self, spec: &TitleSpec) -> Result<Option<Title>> {
        let identity = spec.identity();
        let Some(found) = self.find_title(spec.kind, identity).await? else {
            return Ok(None);
        };
        let held = self.lock_title(found.id).await?;
        if matches!(identity, Identity::Name(_)) {
            let named = self.find_title(spec.kind, identity).await?;
            return Ok(named
                .filter(|_| held.is_some())
                .filter(|named| named.id == found.id));
        }
        Ok(held)
    }

    /// The title a spec names, made if nobody has it yet, and locked
    /// ([`Work::lock_title`]). One that is there takes what it lacks from the spec, except a book:
    /// those are filled from the book catalogue only.
    ///
    /// # Errors
    ///
    /// When the database fails, or the title comes and goes with every look.
    pub async fn find_or_create_title(&mut self, spec: &TitleSpec) -> Result<Title> {
        if let Some(found) = self.find_and_lock(spec).await? {
            if spec.kind == Kind::Book {
                return Ok(found);
            }
            self.fill_title(&found, spec).await?;
            return self.title(found.id).await?.ok_or_else(Failure::lost_race);
        }
        for _ in 0..2 {
            if let Some(id) = self.insert_title(spec).await? {
                return self.title(id).await?.ok_or_else(Failure::lost_race);
            }
            // Another request made it since.
            if let Some(found) = self.find_and_lock(spec).await? {
                return Ok(found);
            }
            if self.is_tvdb_number_taken(spec).await? {
                let without = TitleSpec {
                    tvdb_id: None,
                    ..spec.clone()
                };
                return Box::pin(self.find_or_create_title(&without)).await;
            }
            tracing::warn!("a title was there and gone again; it is made once more");
        }
        Err(Failure::lost_race())
    }

    /// Makes a title. None when one with its identity is there already.
    async fn insert_title(&mut self, spec: &TitleSpec) -> Result<Option<i32>> {
        let genres = self.genre_ids(&spec.genres).await?;
        let key = matches!(spec.identity(), Identity::Name(_)).then(|| title_key(&spec.title));
        let add = "INSERT INTO titles (media_type, tmdb_id, tvdb_id, openlibrary_work_id,
                title_key, title, year, poster_url, runtime_minutes, total_episodes, page_count,
                created_at, updated_at)
            VALUES ($1::mediatype, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $12)
            ON CONFLICT DO NOTHING RETURNING id";
        let add = sqlx::query_scalar(add)
            .bind(spec.kind.stored())
            .bind(spec.tmdb_id)
            .bind(spec.tvdb_id)
            .bind(&spec.work_id)
            .bind(key)
            .bind(&spec.title)
            .bind(spec.year)
            .bind(&spec.poster_url)
            .bind(spec.runtime_minutes)
            .bind(spec.total_episodes)
            .bind(spec.page_count)
            .bind(Utc::now());
        let made: Option<i32> = add.fetch_optional(&mut *self.0).await?;
        if let Some(id) = made {
            self.link_genres(id, &genres).await?;
            self.set_authors(id, &spec.authors).await?;
        }
        Ok(made)
    }

    /// Gives a title what it lacks. One that an answer or a comment named first has little more
    /// than its name.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn fill_title(&mut self, title: &Title, spec: &TitleSpec) -> Result<()> {
        let fill = "UPDATE titles SET poster_url = coalesce(nullif(poster_url, ''), $2),
                runtime_minutes = coalesce(nullif(runtime_minutes, 0), nullif($3, 0)),
                total_episodes = coalesce(nullif(total_episodes, 0), nullif($4, 0)),
                year = coalesce(year, $5), updated_at = $6
            WHERE id = $1";
        let fill = sqlx::query(fill)
            .bind(title.id)
            .bind(&spec.poster_url)
            .bind(spec.runtime_minutes)
            .bind(spec.total_episodes)
            .bind(spec.year)
            .bind(Utc::now());
        fill.execute(&mut *self.0).await?;
        if !spec.genres.is_empty() && self.genres(title.id).await?.is_empty() {
            self.set_genres(title.id, &spec.genres).await?;
        }
        Ok(())
    }

    /// Gives a book its name at the book catalogue, and what it lacks of its details there.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn fill_book(
        &mut self,
        id: i32,
        book: &renar_model_titles::Book,
        poster_url: Option<&str>,
    ) -> Result<()> {
        let fill = "UPDATE titles SET year = coalesce(year, $2),
                poster_url = coalesce(poster_url, $3), page_count = coalesce(page_count, $4),
                overview = coalesce(overview, $5), updated_at = $6,
                title = coalesce(nullif(nullif($7, ''), openlibrary_work_id), title)
            WHERE id = $1";
        let fill = sqlx::query(fill)
            .bind(id)
            .bind(book.year)
            .bind(poster_url)
            .bind(book.page_count)
            .bind(&book.overview)
            .bind(Utc::now())
            .bind(&book.title);
        fill.execute(&mut *self.0).await?;
        if self.authors(id).await?.is_empty() {
            self.set_authors(id, &book.authors).await?;
        }
        if !book.genres.is_empty() && self.genres(id).await?.is_empty() {
            self.set_genres(id, &book.genres).await?;
        }
        Ok(())
    }
}
