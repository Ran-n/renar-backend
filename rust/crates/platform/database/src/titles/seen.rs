/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:07.933663
+ Revised: 	2026/12/28 10:02:10.086482
*/

//! Titles that an answer names though nobody has them yet: each needs a number of Renar's.

use std::collections::{BTreeMap, HashMap};
use std::hash::Hash;

use chrono::{TimeDelta, Utc};
use renar_model_titles::Kind;
use renar_model_titles::fields::{cut, text_cut};
use serde_json::Value;
use sqlx::postgres::PgHasArrayType;
use sqlx::{Decode, Encode, Postgres, Type};

use crate::{Result, Work};

const LONGEST_TITLE: usize = 300;
const LONGEST_POSTER: usize = 500;
/// How old the date of a title may get before it is written again. The cleanup counts in weeks, and
/// everyone who opens the same list would write to the same titles.
pub(super) const SEEN_AGAIN: TimeDelta = TimeDelta::days(1);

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

/// The rows of a batch, by key: two answers at once then make new titles in one order.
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

/// Which titles are written: those last seen before `$6`, and those that lack a year or a poster this
/// answer has. The others are only read, so nobody waits for them.
macro_rules! is_fresh {
    () => {
        "coalesce(last_seen_at >= $6, false) AND (titles.year IS NOT NULL OR given.year IS NULL)
            AND (poster_url IS NOT NULL OR poster IS NULL)"
    };
}

/// The titles of an answer, by one of the two columns that hold a catalogue's key.
macro_rules! given {
    ($type:literal) => {
        concat!(
            "unnest($2::",
            $type,
            "[], $3::text[], $4::int[], $5::text[]) AS given (key, title, year, poster)"
        )
    };
}

/// The statements for one of those columns.
struct Statements {
    /// Reads which titles there are, and whether each is as it should be.
    look: &'static str,
    /// Writes those that aren't, which are held already, and those that are new. The others take no
    /// number: the numbers would run out if every showing of a title used one up.
    write: &'static str,
}

macro_rules! statements {
    ($column:literal, $type:literal) => {
        Statements {
            look: concat!(
                "SELECT key, id, ",
                is_fresh!(),
                " FROM ",
                given!($type),
                " JOIN titles ON media_type = $1::mediatype AND ",
                $column,
                " = key"
            ),
            write: concat!(
                "WITH given AS (SELECT * FROM ",
                given!($type),
                "),
                known AS (SELECT key, id FROM given JOIN titles ON media_type = $1::mediatype AND ",
                $column,
                " = key WHERE ",
                is_fresh!(),
                "),
                written AS (INSERT INTO titles (id, media_type, ",
                $column,
                ", title, year, poster_url, last_seen_at, created_at, updated_at)
                SELECT nextval('titles_id_seq'), $1::mediatype, key, title, year, poster, $7, $7, $7
                FROM given WHERE key NOT IN (SELECT key FROM known)
                ON CONFLICT (media_type, ",
                $column,
                ") WHERE ",
                $column,
                " IS NOT NULL DO UPDATE SET last_seen_at = excluded.last_seen_at,
                    year = coalesce(titles.year, excluded.year),
                    poster_url = coalesce(titles.poster_url, excluded.poster_url)
                RETURNING ",
                $column,
                ", id)
                SELECT key, id FROM known UNION ALL SELECT * FROM written"
            ),
        }
    };
}

const SCREENS: Statements = statements!("tmdb_id", "int");
const BOOKS: Statements = statements!("openlibrary_work_id", "text");

impl Work {
    /// Gives every title of an answer its number. The order of the catalogue's keys isn't that of the
    /// numbers here, by which everybody holds titles, so those that will be written are held first, in a
    /// statement of its own.
    async fn see<K>(
        &mut self,
        (kind, statements): (Kind, &Statements),
        seen: &[Seen<K>],
    ) -> Result<HashMap<K, i32>>
    where
        K: Ord + Hash + Clone + Send + Unpin + Type<Postgres> + PgHasArrayType,
        K: for<'r> Decode<'r, Postgres>,
        Vec<K>: for<'q> Encode<'q, Postgres>,
    {
        let (rows, now) = (batch(seen), Utc::now());
        let look = sqlx::query_as(statements.look)
            .bind(kind.stored())
            .bind(&rows.keys)
            .bind(&rows.titles)
            .bind(&rows.years)
            .bind(&rows.posters)
            .bind(now - SEEN_AGAIN);
        let there: Vec<(K, i32, bool)> = look.fetch_all(&mut *self.0).await?;
        let due = there.iter().filter(|(_, _, is_fresh)| !is_fresh);
        let due: Vec<i32> = due.map(|(_, id, _)| *id).collect();
        if due.is_empty() && there.len() == rows.keys.len() {
            return Ok(there.into_iter().map(|(key, id, _)| (key, id)).collect());
        }
        if !due.is_empty() {
            self.lock_titles(&due).await?;
        }
        let write = sqlx::query_as(statements.write)
            .bind(kind.stored())
            .bind(&rows.keys)
            .bind(&rows.titles)
            .bind(&rows.years)
            .bind(&rows.posters)
            .bind(now - SEEN_AGAIN)
            .bind(now);
        let ids: Vec<(K, i32)> = write.fetch_all(&mut *self.0).await?;
        Ok(ids.into_iter().collect())
    }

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
        self.see((kind, &SCREENS), seen).await
    }

    /// The same for books, by their ids at the book catalogue.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn see_books(&mut self, seen: &[Seen<String>]) -> Result<HashMap<String, i32>> {
        self.see((Kind::Book, &BOOKS), seen).await
    }

    /// Marks one title as seen, for something that will point at it only in a later transaction.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn mark_seen(&mut self, title: i32) -> Result<()> {
        let mark = sqlx::query(
            "UPDATE titles SET last_seen_at = $2
            WHERE id = $1 AND (last_seen_at IS NULL OR last_seen_at < $3)",
        );
        let now = Utc::now();
        let mark = mark.bind(title).bind(now).bind(now - SEEN_AGAIN);
        mark.execute(&mut *self.0).await?;
        Ok(())
    }
}
