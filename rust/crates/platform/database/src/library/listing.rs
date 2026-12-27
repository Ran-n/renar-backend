/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:01:23.262493
+ Revised: 	2026/12/27 18:12:53.827933
*/

//! Which of someone's entries a list shows.

use renar_model_titles::Kind;

use super::Entry;
use super::entry::select_entries;
use crate::{Result, Work};

/// The filters of a list of entries.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Listed {
    /// Whose entries.
    pub user: i32,
    /// Only this kind of title.
    pub kind: Option<Kind>,
    /// Only with this status, by its name.
    pub status: Option<&'static str>,
    /// Only favourites.
    pub favorites_only: bool,
    /// Only titles whose name, original name or a name the film catalogue gave has this in it.
    pub search: Option<String>,
}

/// The conditions of [`Listed`], bound as `$1` to `$5` by [`bind_listed`].
macro_rules! listed_entries {
    () => {
        "media_items.user_id = $1
            AND ($2::text IS NULL OR titles.media_type = $2::mediatype)
            AND ($3::text IS NULL OR media_items.status = $3::watchstatus)
            AND (NOT $4 OR media_items.is_favorite)
            AND ($5::text IS NULL OR titles.title ILIKE $5 ESCAPE '\\'
                OR titles.original_title ILIKE $5 ESCAPE '\\'
                OR EXISTS (SELECT FROM tmdb_cache WHERE title_id = titles.id AND kind = 'details'
                    AND (payload ->> 'title' ILIKE $5 ESCAPE '\\'
                        OR payload ->> 'name' ILIKE $5 ESCAPE '\\')))"
    };
}
pub(crate) use listed_entries;

/// A text as it stands, inside a pattern of `ILIKE`.
fn contains(text: &str) -> String {
    let plain = text
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_");
    format!("%{plain}%")
}

/// What the conditions of [`listed_entries`] are bound to.
pub(super) trait Bind<'q>: Sized {
    fn and<T>(self, value: T) -> Self
    where
        T: 'q + sqlx::Encode<'q, sqlx::Postgres> + sqlx::Type<sqlx::Postgres>;
}

impl<'q, O> Bind<'q>
    for sqlx::query::QueryScalar<'q, sqlx::Postgres, O, sqlx::postgres::PgArguments>
{
    fn and<T>(self, value: T) -> Self
    where
        T: 'q + sqlx::Encode<'q, sqlx::Postgres> + sqlx::Type<sqlx::Postgres>,
    {
        self.bind(value)
    }
}

impl<'q, O> Bind<'q> for sqlx::query::QueryAs<'q, sqlx::Postgres, O, sqlx::postgres::PgArguments> {
    fn and<T>(self, value: T) -> Self
    where
        T: 'q + sqlx::Encode<'q, sqlx::Postgres> + sqlx::Type<sqlx::Postgres>,
    {
        self.bind(value)
    }
}

/// Binds the filters, in the order [`listed_entries`] counts them.
pub(super) fn bind_listed<'q, Q: Bind<'q>>(query: Q, listed: &Listed) -> Q {
    let search = listed.search.as_deref().filter(|text| !text.is_empty());
    query
        .and(listed.user)
        .and(listed.kind.map(Kind::stored))
        .and(listed.status)
        .and(listed.favorites_only)
        .and(search.map(contains))
}

impl Work {
    /// A page of the entries a filter lets through, the last touched first.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn listed_entries(
        &mut self,
        listed: &Listed,
        (limit, offset): (i64, i64),
    ) -> Result<Vec<Entry>> {
        let page = concat!(
            select_entries!(),
            "WHERE ",
            listed_entries!(),
            " ORDER BY media_items.updated_at DESC, media_items.id DESC LIMIT $6 OFFSET $7"
        );
        let page = bind_listed(sqlx::query_as(page), listed)
            .bind(limit)
            .bind(offset);
        Ok(page.fetch_all(&mut *self.0).await?)
    }

    /// These entries of someone, in the order given. One that is gone or isn't theirs is left out.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn entries(&mut self, user: i32, ids: &[i32]) -> Result<Vec<Entry>> {
        let list = concat!(
            select_entries!(),
            "WHERE media_items.user_id = $1 AND media_items.id = ANY($2)
            ORDER BY array_position($2, media_items.id)"
        );
        let list = sqlx::query_as(list).bind(user).bind(ids);
        Ok(list.fetch_all(&mut *self.0).await?)
    }
}
