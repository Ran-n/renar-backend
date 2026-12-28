/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 18:30:31.672363
+ Revised: 	2026/12/28 04:41:28.728299
*/

//! Deleting the titles that an answer showed and nobody kept, and the people of no title.
//!
//! Each batch is a transaction of its own, so a failure leaves the earlier ones deleted. It locks
//! its rows and looks again before it deletes: a request that refers to a title locks it first
//! ([`Work::lock_title`]), so either its reference is seen here, or the title is gone for it.

use chrono::{DateTime, Utc};

use crate::{Database, Result, Work};

const BATCH: i64 = 1000;

/// Whether something that is kept points at a title.
macro_rules! is_kept {
    ($title:literal) => {
        concat!(
            "(EXISTS (SELECT FROM media_items WHERE title_id = ",
            $title,
            ") OR EXISTS (SELECT FROM comments WHERE title_id = ",
            $title,
            ") OR EXISTS (SELECT FROM reviews WHERE title_id = ",
            $title,
            ") OR EXISTS (SELECT FROM list_items WHERE title_id = ",
            $title,
            ") OR EXISTS (SELECT FROM episode_rating_aggregates WHERE rating_count > 0 AND title_id = ",
            $title,
            ") OR EXISTS (SELECT FROM user_badges WHERE title_id = ",
            $title,
            ") OR EXISTS (SELECT FROM user_badge_titles WHERE title_id = ",
            $title,
            ") OR EXISTS (SELECT FROM title_redirects WHERE new_id = ",
            $title,
            "))"
        )
    };
}

/// A title nobody saw since `$1` and nothing points at, nor at the other end of one of its links.
macro_rules! stale_titles {
    ($more:literal) => {
        concat!(
            "SELECT id FROM titles WHERE coalesce(last_seen_at, created_at) < $1 AND NOT ",
            is_kept!("titles.id"),
            " AND NOT EXISTS (SELECT FROM title_adaptations WHERE source_title_id = titles.id AND ",
            is_kept!("adaptation_title_id"),
            ") AND NOT EXISTS (SELECT FROM title_adaptations
                WHERE adaptation_title_id = titles.id AND ",
            is_kept!("source_title_id"),
            ")",
            $more
        )
    };
}

/// A person of no title whom no answer named since `$1`.
macro_rules! stale_people {
    ($more:literal) => {
        concat!(
            "SELECT id FROM people WHERE (last_seen_at IS NULL OR last_seen_at < $1)
                AND NOT EXISTS (SELECT FROM title_people WHERE person_id = people.id)",
            $more
        )
    };
}

/// What hangs from a title and doesn't go with it by itself.
const PARTS: [&str; 8] = [
    // Totals of no grade at all: whoever gave one took it back, or is gone.
    "DELETE FROM episode_rating_aggregates WHERE title_id = ANY($1)",
    "DELETE FROM tmdb_cache WHERE title_id = ANY($1)",
    "DELETE FROM episodes WHERE title_id = ANY($1)",
    "DELETE FROM title_people WHERE title_id = ANY($1)",
    "DELETE FROM title_genres WHERE title_id = ANY($1)",
    "DELETE FROM title_companies WHERE title_id = ANY($1)",
    "DELETE FROM title_networks WHERE title_id = ANY($1)",
    "DELETE FROM title_countries WHERE title_id = ANY($1)",
];

impl Work {
    async fn stale(
        &mut self,
        query: &'static str,
        since: DateTime<Utc>,
        among: &[i32],
    ) -> Result<Vec<i32>> {
        let find = sqlx::query_scalar(query).bind(since).bind(among);
        Ok(find.fetch_all(&mut *self.0).await?)
    }

    /// Deletes those of the titles that are still nobody's. How many.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn drop_stale_titles(&mut self, ids: &[i32], since: DateTime<Utc>) -> Result<usize> {
        let lock = "SELECT id FROM titles WHERE id = ANY($1) ORDER BY id FOR UPDATE";
        sqlx::query(lock).bind(ids).execute(&mut *self.0).await?;
        // A statement of its own: it sees every reference committed before the lock was had.
        let again = stale_titles!(" AND id = ANY($2)");
        let gone = self.stale(again, since, ids).await?;
        for part in PARTS {
            sqlx::query(part).bind(&gone).execute(&mut *self.0).await?;
        }
        let delete = sqlx::query("DELETE FROM titles WHERE id = ANY($1)").bind(&gone);
        delete.execute(&mut *self.0).await?;
        Ok(gone.len())
    }

    async fn drop_stale_people(&mut self, ids: &[i32], since: DateTime<Utc>) -> Result<usize> {
        let again = stale_people!(" AND id = ANY($2) ORDER BY id FOR UPDATE");
        let gone = self.stale(again, since, ids).await?;
        let delete = sqlx::query("DELETE FROM people WHERE id = ANY($1)").bind(&gone);
        delete.execute(&mut *self.0).await?;
        Ok(gone.len())
    }
}

impl Database {
    /// The first stale titles after one, at most a batch of them.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn stale_titles(&self, since: DateTime<Utc>, after: i32) -> Result<Vec<i32>> {
        let find = sqlx::query_scalar(stale_titles!(" AND id > $3 ORDER BY id LIMIT $2"));
        let mut work = self.begin().await?;
        let find = find.bind(since).bind(BATCH).bind(after);
        Ok(find.fetch_all(&mut *work.0).await?)
    }

    async fn stale_people(&self, since: DateTime<Utc>, after: i32) -> Result<Vec<i32>> {
        let find = sqlx::query_scalar(stale_people!(" AND id > $3 ORDER BY id LIMIT $2"));
        let mut work = self.begin().await?;
        let find = find.bind(since).bind(BATCH).bind(after);
        Ok(find.fetch_all(&mut *work.0).await?)
    }

    /// Deletes the titles nobody kept nor saw since a moment, and then the people of no title. How
    /// many of each.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn drop_leftovers(&self, since: DateTime<Utc>) -> Result<(usize, usize)> {
        let (mut titles, mut people) = (0, 0);
        // Each batch goes on after the last: all those before it are kept.
        let mut after = 0;
        while let batch = self.stale_titles(since, after).await?
            && let Some(last) = batch.last()
        {
            after = *last;
            let mut work = self.begin().await?;
            titles += work.drop_stale_titles(&batch, since).await?;
            work.commit().await?;
        }
        after = 0;
        while let batch = self.stale_people(since, after).await?
            && let Some(last) = batch.last()
        {
            after = *last;
            let mut work = self.begin().await?;
            people += work.drop_stale_people(&batch, since).await?;
            work.commit().await?;
        }
        Ok((titles, people))
    }
}
