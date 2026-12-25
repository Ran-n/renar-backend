/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:07.413576
+ Revised: 	2026/12/25 16:38:49.744480
*/

//! Which films and series are based on which books.

use chrono::{DateTime, Utc};
use renar_model_titles::{Closeness, Kind};
use sqlx::{AssertSqlSafe, FromRow};

use super::Title;
use crate::{Result, Work};

/// A link of a title: the title at its other end, and how close it is.
pub type Link = (i32, Closeness);

/// The title at the other end of a link, as its page shows it.
#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct Linked {
    /// Its number.
    pub id: i32,
    /// What it is.
    #[sqlx(try_from = "String")]
    pub kind: Kind,
    /// Its name.
    pub title: String,
    /// The year it came out.
    pub year: Option<i32>,
    /// Whether it has a poster.
    pub has_poster: bool,
    /// How close it is: `direct`, `part` or `whole`.
    pub closeness: String,
    /// Whether whoever asks has it.
    pub in_library: bool,
}

/// The column of a title of this kind in the table of links, and that of the other end.
const fn sides(kind: Kind) -> (&'static str, &'static str) {
    match kind {
        Kind::Book => ("source_title_id", "adaptation_title_id"),
        Kind::Film | Kind::Series => ("adaptation_title_id", "source_title_id"),
    }
}

impl Work {
    /// Locks a title and those its links name, in the order the cleanup takes them. Gives those
    /// that are still there; none when the title itself is gone.
    async fn lock_linked(&mut self, title: i32, links: &[Link]) -> Result<Option<Vec<i32>>> {
        let ids: Vec<i32> = links.iter().map(|(id, _)| *id).chain([title]).collect();
        let lock = "SELECT id FROM titles WHERE id = ANY($1) ORDER BY id FOR NO KEY UPDATE";
        let lock = sqlx::query_scalar(lock).bind(ids);
        let live: Vec<i32> = lock.fetch_all(&mut *self.0).await?;
        Ok(live.contains(&title).then_some(live))
    }

    /// Keeps what a title is linked to. `is_whole` says that there are no others, so the ones that
    /// were stored and aren't named go. Whether every linked title is still there; none when the
    /// title itself isn't.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn store_links(
        &mut self,
        title: &Title,
        (links, is_whole): (&[Link], bool),
    ) -> Result<Option<bool>> {
        let Some(live) = self.lock_linked(title.id, links).await? else {
            return Ok(None);
        };
        let (side, other) = sides(title.kind);
        let kept = links
            .iter()
            .filter(|(id, _)| live.contains(id) && *id != title.id);
        let (ids, names): (Vec<i32>, Vec<&str>) = kept.map(|(id, link)| (*id, link.name())).unzip();
        // Of two links between the same titles the last one counts.
        let store = format!(
            "INSERT INTO title_adaptations ({side}, {other}, match, fetched_at)
            SELECT DISTINCT ON (id) $1, id, link::adaptationmatch, $4
            FROM unnest($2::int[], $3::text[]) WITH ORDINALITY AS given (id, link, place)
            ORDER BY id, place DESC
            ON CONFLICT (source_title_id, adaptation_title_id)
            DO UPDATE SET match = excluded.match, fetched_at = excluded.fetched_at"
        );
        let store = sqlx::query(AssertSqlSafe(store))
            .bind(title.id)
            .bind(&ids)
            .bind(names)
            .bind(Utc::now());
        store.execute(&mut *self.0).await?;
        if is_whole {
            let drop =
                format!("DELETE FROM title_adaptations WHERE {side} = $1 AND {other} <> ALL($2)");
            let drop = sqlx::query(AssertSqlSafe(drop)).bind(title.id).bind(&ids);
            drop.execute(&mut *self.0).await?;
        }
        Ok(Some(links.iter().all(|(id, _)| live.contains(id))))
    }

    /// Notes when Wikidata was asked about a title.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn mark_checked(&mut self, title: i32, at: DateTime<Utc>) -> Result<()> {
        let mark = sqlx::query("UPDATE titles SET adaptations_checked_at = $2 WHERE id = $1");
        mark.bind(title).bind(at).execute(&mut *self.0).await?;
        Ok(())
    }

    /// Notes what Wikidata calls a title.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn set_item(&mut self, title: i32, item: &str) -> Result<()> {
        let set = sqlx::query("UPDATE titles SET wikidata_id = $2 WHERE id = $1");
        set.bind(title).bind(item).execute(&mut *self.0).await?;
        Ok(())
    }

    /// The titles a title is linked to, the oldest first.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn linked_titles(&mut self, title: &Title, user: i32) -> Result<Vec<Linked>> {
        let (side, other) = sides(title.kind);
        let list = format!(
            "SELECT id, media_type::text AS kind, title, year,
                coalesce(poster_url, '') <> '' AS has_poster, match::text AS closeness,
                EXISTS (SELECT FROM media_items WHERE user_id = $2 AND title_id = titles.id)
                    AS in_library
            FROM titles JOIN title_adaptations ON {other} = id WHERE {side} = $1
            ORDER BY year ASC NULLS LAST, title"
        );
        let list = sqlx::query_as(AssertSqlSafe(list))
            .bind(title.id)
            .bind(user);
        Ok(list.fetch_all(&mut *self.0).await?)
    }
}
