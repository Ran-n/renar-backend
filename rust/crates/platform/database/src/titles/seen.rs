/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:07.933663
+ Revised: 	2026/12/25 16:38:50.164400
*/

//! Titles that an answer names though nobody has them yet: each needs a number of Renar's.

use std::collections::{BTreeMap, HashMap};

use chrono::Utc;
use renar_model_titles::Kind;
use renar_model_titles::fields::{cut, text_cut};
use serde_json::Value;

use crate::{Result, Work};

const LONGEST_TITLE: usize = 300;
const LONGEST_POSTER: usize = 500;

/// A title as an answer of a catalogue names it. `K` is its number or id there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Seen<K> {
    /// Its number or id.
    pub key: K,
    /// Its name.
    pub title: String,
    /// The year it came out.
    pub year: Option<i32>,
    /// Its poster.
    pub poster_url: Option<String>,
}

/// The rows of a batch, by key: two answers at once then lock them in one order.
struct Batch<K> {
    keys: Vec<K>,
    titles: Vec<String>,
    years: Vec<Option<i32>>,
    posters: Vec<Option<String>>,
}

fn batch<K: Ord + Clone>(seen: &[Seen<K>]) -> Batch<K> {
    let mut rows = BTreeMap::new();
    for one in seen {
        let name = Value::String(one.title.clone());
        if let Some(title) = text_cut(Some(&name), LONGEST_TITLE) {
            rows.insert(one.key.clone(), (title, one));
        }
    }
    let mut batch = Batch {
        keys: Vec::new(),
        titles: Vec::new(),
        years: Vec::new(),
        posters: Vec::new(),
    };
    for (key, (title, one)) in rows {
        batch.keys.push(key);
        batch.titles.push(title);
        batch.years.push(one.year);
        let poster = one
            .poster_url
            .as_deref()
            .filter(|poster| !poster.is_empty());
        batch
            .posters
            .push(poster.map(|poster| cut(poster, LONGEST_POSTER)));
    }
    batch
}

/// The statement for one of the two columns that hold a catalogue's key.
macro_rules! see {
    ($column:literal, $type:literal) => {
        concat!(
            "INSERT INTO titles (media_type, ",
            $column,
            ", title, year, poster_url, last_seen_at, created_at, updated_at)
            SELECT $1::mediatype, key, title, year, poster, $6, $6, $6
            FROM unnest($2::",
            $type,
            "[], $3::text[], $4::int[], $5::text[]) AS given (key, title, year, poster)
            ON CONFLICT (media_type, ",
            $column,
            ") WHERE ",
            $column,
            " IS NOT NULL DO UPDATE SET last_seen_at = excluded.last_seen_at,
                year = coalesce(titles.year, excluded.year),
                poster_url = coalesce(titles.poster_url, excluded.poster_url)
            RETURNING ",
            $column,
            ", id"
        )
    };
}

impl Work {
    /// Gives every film or series of an answer its number, by its number at the film catalogue. One
    /// without a name gets none. The cleanup keeps a title that was seen lately.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn see_screens(
        &mut self,
        kind: Kind,
        seen: &[Seen<i32>],
    ) -> Result<HashMap<i32, i32>> {
        let rows = batch(seen);
        let see = sqlx::query_as(see!("tmdb_id", "int"))
            .bind(kind.stored())
            .bind(rows.keys)
            .bind(rows.titles)
            .bind(rows.years)
            .bind(rows.posters)
            .bind(Utc::now());
        let ids: Vec<(i32, i32)> = see.fetch_all(&mut *self.0).await?;
        Ok(ids.into_iter().collect())
    }

    /// The same for books, by their ids at the book catalogue.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn see_books(&mut self, seen: &[Seen<String>]) -> Result<HashMap<String, i32>> {
        let rows = batch(seen);
        let see = sqlx::query_as(see!("openlibrary_work_id", "text"))
            .bind(Kind::Book.stored())
            .bind(rows.keys)
            .bind(rows.titles)
            .bind(rows.years)
            .bind(rows.posters)
            .bind(Utc::now());
        let ids: Vec<(String, i32)> = see.fetch_all(&mut *self.0).await?;
        Ok(ids.into_iter().collect())
    }

    /// Marks one title as seen, for something that will point at it only in a later transaction.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn mark_seen(&mut self, title: i32) -> Result<()> {
        let mark = sqlx::query("UPDATE titles SET last_seen_at = $2 WHERE id = $1");
        let mark = mark.bind(title).bind(Utc::now());
        mark.execute(&mut *self.0).await?;
        Ok(())
    }
}
