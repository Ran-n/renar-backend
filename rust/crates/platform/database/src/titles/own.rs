/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/26 01:26:02.374418
+ Revised: 	2026/12/28 05:07:06.538363
*/

//! What one account has on a title that others may use too.
//!
//! A title is everyone's. What a single account's file says of one may only change what is that
//! account's: its things go to another title, and everybody else's stay where they are.

use chrono::Utc;

use super::{Adopts, Identity, Title, TitleSpec};
use crate::{Result, Work};

/// What of the account's goes when it has the same on the title its things move to: that one
/// counts, as when two titles are joined.
const TWICE: [&str; 6] = [
    "DELETE FROM review_likes WHERE review_id IN (SELECT gone.id FROM reviews AS gone
        JOIN reviews AS kept USING (user_id)
        WHERE gone.title_id = $1 AND kept.title_id = $2 AND user_id = $3)",
    "DELETE FROM review_reports WHERE review_id IN (SELECT gone.id FROM reviews AS gone
        JOIN reviews AS kept USING (user_id)
        WHERE gone.title_id = $1 AND kept.title_id = $2 AND user_id = $3)",
    "DELETE FROM reviews AS gone USING reviews AS kept WHERE gone.title_id = $1
        AND kept.title_id = $2 AND gone.user_id = $3 AND kept.user_id = $3",
    "DELETE FROM list_items AS gone USING list_items AS kept, lists WHERE gone.title_id = $1
        AND kept.title_id = $2 AND gone.list_id = kept.list_id AND lists.id = gone.list_id
        AND lists.user_id = $3",
    "DELETE FROM user_badges AS gone USING user_badges AS kept WHERE gone.title_id = $1
        AND kept.title_id = $2 AND gone.user_id = $3 AND kept.user_id = $3
        AND kept.badge_code = gone.badge_code AND kept.tier = gone.tier",
    "DELETE FROM user_badge_titles AS gone USING user_badge_titles AS kept, user_badges
        WHERE gone.title_id = $1 AND kept.title_id = $2 AND gone.badge_id = kept.badge_id
        AND user_badges.id = gone.badge_id AND user_badges.user_id = $3",
];
/// What moves. A thread that somebody else answered is theirs too, so it stays.
const MOVED: [&str; 5] = [
    "UPDATE reviews SET title_id = $2 WHERE title_id = $1 AND user_id = $3",
    "UPDATE list_items SET title_id = $2 FROM lists
        WHERE lists.id = list_id AND title_id = $1 AND user_id = $3",
    "UPDATE user_badges SET title_id = $2 WHERE title_id = $1 AND user_id = $3",
    "UPDATE user_badge_titles SET title_id = $2 FROM user_badges
        WHERE user_badges.id = badge_id AND user_badge_titles.title_id = $1 AND user_id = $3",
    "WITH RECURSIVE thread AS (
            SELECT id AS root, id, user_id FROM comments WHERE title_id = $1
            UNION ALL SELECT root, reply.id, reply.user_id
            FROM thread JOIN comments AS reply ON reply.parent_id = thread.id)
        UPDATE comments SET title_id = $2 WHERE title_id = $1
            AND id NOT IN (SELECT root FROM thread WHERE user_id IS DISTINCT FROM $3)",
];
/// The totals that the moved grades left at nobody's, which say nothing any more. One that somebody
/// writes to at this moment stays, and isn't waited for: they may be waiting for what this holds.
const NOBODYS: &str = "DELETE FROM episode_rating_aggregates
    WHERE (title_id, season, episode) IN (
        SELECT title_id, season, episode FROM episode_rating_aggregates
        WHERE title_id = $1 AND rating_count = 0 FOR UPDATE SKIP LOCKED)";

impl Work {
    /// Whether anyone but this account has an entry, a review, a list with it or a comment on a
    /// title. The caller holds the title ([`Work::lock_title`]).
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn is_used_by_others(&mut self, title: i32, but: i32) -> Result<bool> {
        let used = "WITH RECURSIVE thread AS (
                SELECT id, user_id FROM comments WHERE title_id = $1
                UNION ALL SELECT reply.id, reply.user_id
                FROM thread JOIN comments AS reply ON reply.parent_id = thread.id)
            SELECT EXISTS (SELECT FROM media_items
                    WHERE title_id = $1 AND user_id IS DISTINCT FROM $2)
                OR EXISTS (SELECT FROM reviews WHERE title_id = $1 AND user_id IS DISTINCT FROM $2)
                OR EXISTS (SELECT FROM list_items JOIN lists ON lists.id = list_id
                    WHERE title_id = $1 AND user_id IS DISTINCT FROM $2)
                OR EXISTS (SELECT FROM thread WHERE user_id IS DISTINCT FROM $2)";
        let used = sqlx::query_scalar(used).bind(title).bind(but);
        Ok(used.fetch_one(&mut *self.0).await?)
    }

    /// The title that a row of an account's file names, made if nobody has it yet, and locked. One
    /// known only by its number at `TheTVDB` is given the other number of the spec if that is
    /// allowed; if not, or another title has it, what the account has there moves along. Gives the
    /// pictures too, as [`Work::move_own`] does.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn title_for(
        &mut self,
        (user, adopts): (i32, Adopts),
        spec: &TitleSpec,
    ) -> Result<(Title, Vec<i32>)> {
        let Some(held) = self.half_numbered(spec).await? else {
            return Ok((self.find_or_create_title(spec).await?, Vec::new()));
        };
        match self.adopt_title(&held, (spec, adopts)).await? {
            Some(title) => Ok((title, Vec::new())),
            None => self.move_own((user, &held), spec).await,
        }
    }

    /// Moves what an account has on a title to the one a spec names, which is made if nobody has
    /// it yet. Gives that title, and the pictures that were taken down with an entry of a title the
    /// account has twice, for whoever ends the transaction to drop.
    ///
    /// It holds the titles before it knows which entries it writes, the other way round than a request: call
    /// it in a transaction that gives way ([`crate::Database::begin_giving_way`]).
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn move_own(
        &mut self,
        (user, from): (i32, &Title),
        spec: &TitleSpec,
    ) -> Result<(Title, Vec<i32>)> {
        let target = self.find_or_create_title(spec).await?;
        let to = target.id;
        if to == from.id {
            return Ok((target, Vec::new()));
        }
        let twice =
            "SELECT gone.id FROM media_items AS gone JOIN media_items AS kept USING (user_id)
            WHERE gone.title_id = $1 AND kept.title_id = $2 AND user_id = $3";
        let twice = sqlx::query_scalar(twice).bind(from.id).bind(to).bind(user);
        let twice: Vec<i32> = twice.fetch_all(&mut *self.0).await?;
        if !twice.is_empty() {
            let from = from.id;
            tracing::warn!("user_id={user} has both title {from} and title {to}: one entry goes");
        }
        let pictures = self.delete_entries(&twice).await?;
        let entry = "UPDATE media_items SET title_id = $2, updated_at = $4
            WHERE title_id = $1 AND user_id = $3";
        let entry = sqlx::query(entry).bind(from.id).bind(to).bind(user);
        entry.bind(Utc::now()).execute(&mut *self.0).await?;
        for sql in TWICE.into_iter().chain(MOVED) {
            let run = sqlx::query(sql).bind(from.id).bind(to).bind(user);
            run.execute(&mut *self.0).await?;
        }
        let nobodys = sqlx::query(NOBODYS).bind(from.id);
        nobodys.execute(&mut *self.0).await?;
        tracing::info!(
            "what user_id={user} has on title {} moved to title {to}",
            from.id
        );
        Ok((target, pictures))
    }

    /// Whether another title has the number at `TheTVDB` that a spec gives beside its number at
    /// the film catalogue.
    pub(super) async fn is_tvdb_number_taken(&mut self, spec: &TitleSpec) -> Result<bool> {
        let (Some(_), Some(number)) = (spec.tmdb_id, spec.tvdb_id) else {
            return Ok(false);
        };
        let holder = self.find_title(spec.kind, Identity::Tvdb(number)).await?;
        Ok(holder.is_some_and(|holder| holder.tmdb_id != spec.tmdb_id))
    }
}
