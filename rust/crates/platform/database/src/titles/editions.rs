/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:07.013198
+ Revised: 	2026/12/25 16:38:49.451521
*/

//! The editions of books.

use renar_model_titles::Edition;
use sqlx::{Acquire, FromRow, Postgres, Transaction};

use crate::{Failure, Result, Work};

const KEYS: &[&str] = &[
    "editions_isbn_13_key",
    "editions_openlibrary_edition_id_key",
];

/// An edition that is stored.
#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct StoredEdition {
    /// Its number.
    pub id: i32,
    /// Its id at the book catalogue.
    pub edition_id: String,
    /// Its ISBN of thirteen digits.
    pub isbn_13: Option<String>,
    /// Its ISBN of ten.
    pub isbn_10: Option<String>,
    /// Its pages.
    pub page_count: Option<i32>,
    /// Who printed it.
    pub publisher: Option<String>,
    /// When.
    pub publish_year: Option<i32>,
    /// Its language, in the three letters libraries use.
    pub language: Option<String>,
    /// The number of its cover.
    pub cover_id: Option<i32>,
}

macro_rules! edition_columns {
    () => {
        "id, openlibrary_edition_id AS edition_id, isbn_13, isbn_10, page_count, publisher,
        publish_year, language, cover_id"
    };
}

impl StoredEdition {
    fn is_as(&self, edition: &Edition) -> bool {
        self.isbn_13 == edition.isbn_13
            && self.isbn_10 == edition.isbn_10
            && self.page_count == edition.page_count
            && self.publisher == edition.publisher
            && self.publish_year == edition.publish_year
            && self.language == edition.language
            && self.cover_id == edition.cover_id
    }
}

/// Stores an edition, or brings it up to date. None when another edition has its ISBN.
async fn store(
    point: &mut Transaction<'_, Postgres>,
    title: i32,
    edition: &Edition,
) -> Result<Option<StoredEdition>> {
    let store = concat!(
        "INSERT INTO editions (title_id, openlibrary_edition_id, isbn_13, isbn_10, page_count,
            publisher, publish_year, language, cover_id)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
        ON CONFLICT (openlibrary_edition_id) DO UPDATE SET isbn_13 = excluded.isbn_13,
            isbn_10 = excluded.isbn_10, page_count = excluded.page_count,
            publisher = excluded.publisher, publish_year = excluded.publish_year,
            language = excluded.language, cover_id = excluded.cover_id
        RETURNING ",
        edition_columns!()
    );
    let store = sqlx::query_as(store)
        .bind(title)
        .bind(&edition.edition_id)
        .bind(&edition.isbn_13)
        .bind(&edition.isbn_10)
        .bind(edition.page_count)
        .bind(&edition.publisher)
        .bind(edition.publish_year)
        .bind(&edition.language)
        .bind(edition.cover_id);
    match store.fetch_one(&mut **point).await.map_err(Failure::from) {
        Ok(stored) => Ok(Some(stored)),
        Err(failure) if failure.is_duplicate_of(KEYS) => Ok(None),
        Err(failure) => Err(failure),
    }
}

impl Work {
    /// An edition by its number.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn edition(&mut self, id: i32) -> Result<Option<StoredEdition>> {
        let find = concat!(
            "SELECT ",
            edition_columns!(),
            " FROM editions WHERE id = $1"
        );
        let find = sqlx::query_as(find).bind(id);
        Ok(find.fetch_optional(&mut *self.0).await?)
    }

    /// Those of these editions that are there.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn editions(&mut self, ids: &[i32]) -> Result<Vec<StoredEdition>> {
        let list = concat!(
            "SELECT ",
            edition_columns!(),
            " FROM editions WHERE id = ANY($1)"
        );
        let list = sqlx::query_as(list).bind(ids);
        Ok(list.fetch_all(&mut *self.0).await?)
    }

    /// Stores an edition of a book, or brings it up to date. An ISBN that another edition has
    /// stays that one's: the book catalogue has some records twice.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn store_edition(&mut self, title: i32, edition: &Edition) -> Result<StoredEdition> {
        let mut point = self.0.begin().await?;
        if let Some(stored) = store(&mut point, title, edition).await? {
            point.commit().await?;
            return Ok(stored);
        }
        point.rollback().await?;
        tracing::info!("edition {} is stored without its ISBN", edition.edition_id);
        let edition = Edition {
            isbn_13: None,
            ..edition.clone()
        };
        let stored = store(&mut self.0, title, &edition).await?;
        stored.ok_or_else(Failure::lost_race)
    }

    /// The same for a page of them. Those that are stored as they are cost one question together.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn store_editions(
        &mut self,
        title: i32,
        editions: &[Edition],
    ) -> Result<Vec<StoredEdition>> {
        let ids: Vec<&str> = editions.iter().map(|one| one.edition_id.as_str()).collect();
        let known = concat!(
            "SELECT ",
            edition_columns!(),
            " FROM editions WHERE openlibrary_edition_id = ANY($1)"
        );
        let known = sqlx::query_as(known).bind(ids);
        let known: Vec<StoredEdition> = known.fetch_all(&mut *self.0).await?;
        let mut stored = Vec::with_capacity(editions.len());
        for edition in editions {
            let same = known
                .iter()
                .find(|known| known.edition_id == edition.edition_id && known.is_as(edition));
            stored.push(match same {
                Some(same) => same.clone(),
                None => self.store_edition(title, edition).await?,
            });
        }
        Ok(stored)
    }
}
