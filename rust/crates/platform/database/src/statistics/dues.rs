/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/27 16:45:59.522225
+ Revised: 	2026/12/29 17:07:27.636471
*/

//! Whose badges have to be looked at, and what was looked at last.
//!
//! The database itself writes down who is due, in the transaction of the watch (triggers of
//! `0006_badge_dues.sql`), and when a catalogue changed something that badges depend on.

use chrono::{DateTime, Utc};
use sqlx::FromRow;

use crate::{Database, Result, Work};

/// What of an account is new since its badges were worked out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Due {
    /// The watches from this event on.
    Since(i64),
    /// Something was taken away or changed: all of it has to be looked at.
    Everything,
}

/// What waits to be looked at of an account.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Waiting {
    /// What is new.
    pub due: Due,
    /// Set when some of it came of an import, or of new rules: only what was done since this moment
    /// is news.
    pub news_from: Option<DateTime<Utc>>,
}

/// The last time an account's badges were worked out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, FromRow)]
pub struct Evaluation {
    /// When.
    pub evaluated_at: DateTime<Utc>,
    /// From when on time alone changes what its whole history earns.
    pub whole_from: DateTime<Utc>,
}

/// A title may have changed in a transaction that began a while before it could be seen. Looking at
/// a history once more changes nothing.
///
/// It starts from the few titles that changed lately and asks of each whether the account has it. As
/// a join, the database could read the whole library instead.
const FACTS: &str = "SELECT EXISTS (SELECT FROM title_fact_changes AS changed
    WHERE changed_at >= $2 - interval '15 minutes'
    AND (SELECT true FROM media_items
        WHERE user_id = $1 AND title_id = changed.title_id LIMIT 1))";
/// Who brought a watch of one of these titles that may count as seen on air, as in `awards.rs`, and who
/// tapped an episode while it was open as leaked, if that leak was closed since: its badges go.
const TO_LOOK_AT: &str = "SELECT user_id FROM media_items
        JOIN episode_watches ON media_item_id = media_items.id
        JOIN episodes ON episodes.title_id = media_items.title_id
            AND episodes.season = episode_watches.season AND episode_number = episode
    WHERE media_items.title_id = ANY($1) AND _is_brought(date_origin, from_export)
        AND air_date BETWEEN (watched_at AT TIME ZONE 'UTC')::date - 3
            AND (watched_at AT TIME ZONE 'UTC')::date + 2
    UNION SELECT user_id FROM episode_leaks
        JOIN media_items ON media_items.title_id = episode_leaks.title_id
        JOIN watch_events ON media_item_id = media_items.id
            AND watch_events.season = episode_leaks.season AND episode = episode_number
    WHERE episode_leaks.title_id = ANY($1) AND date_origin = 'marked'
        AND watched_at BETWEEN opened_at AND refused_at
    ORDER BY user_id";
const LOOKED_AT: &str = "WITH held AS MATERIALIZED (
        SELECT title_id FROM title_fact_changes WHERE title_id = ANY($1) ORDER BY title_id FOR UPDATE
    )
    UPDATE title_fact_changes AS changed SET looked_at = given.at
    FROM held JOIN unnest($1::int[], $2::timestamptz[]) AS given (title, at) ON title = held.title_id
    WHERE changed.title_id = held.title_id";
const SAVE: &str = "INSERT INTO badge_evaluations (user_id, evaluated_at, whole_from)
    VALUES ($1, now(), $2)
    ON CONFLICT (user_id) DO UPDATE SET evaluated_at = excluded.evaluated_at,
        whole_from = excluded.whole_from";

impl Work {
    /// What of an account waits to be looked at, held until the transaction ends. None also while a
    /// change of it isn't committed yet: whoever makes that one asks again. Waiting for it would
    /// block both, since that change may be waiting for the account.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn badge_due(&mut self, user: i32) -> Result<Option<Waiting>> {
        let find = "SELECT first_event, CASE WHEN is_quiet THEN since END FROM badge_dues
            WHERE user_id = $1 FOR UPDATE SKIP LOCKED";
        let find = sqlx::query_as(find).bind(user);
        let found: Option<(Option<i64>, Option<DateTime<Utc>>)> =
            find.fetch_optional(&mut *self.0).await?;
        Ok(found.map(|(event, news_from)| Waiting {
            due: event.map_or(Due::Everything, Due::Since),
            news_from,
        }))
    }

    /// Notes that an account's badges are worked out from all that this transaction found, and when
    /// they need its whole history next. What was due is done with.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn save_evaluation(&mut self, user: i32, whole_from: DateTime<Utc>) -> Result<()> {
        let save = sqlx::query(SAVE).bind(user).bind(whole_from);
        save.execute(&mut *self.0).await?;
        Ok(())
    }

    /// Forgets what [`Work::badge_due`] gave.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn settle_badge_due(&mut self, user: i32) -> Result<()> {
        let settle = sqlx::query("DELETE FROM badge_dues WHERE user_id = $1").bind(user);
        settle.execute(&mut *self.0).await?;
        Ok(())
    }

    /// The last time an account's badges were worked out, if they ever were.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn last_evaluation(&mut self, user: i32) -> Result<Option<Evaluation>> {
        let find = "SELECT evaluated_at, whole_from FROM badge_evaluations WHERE user_id = $1";
        let find = sqlx::query_as(find).bind(user);
        Ok(find.fetch_optional(&mut *self.0).await?)
    }

    /// Whether a catalogue changed something that badges depend on, of a title an account has, since
    /// a moment.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn has_changed_titles(&mut self, user: i32, since: DateTime<Utc>) -> Result<bool> {
        let find = sqlx::query_scalar(FACTS).bind(user).bind(since);
        Ok(find.fetch_one(&mut *self.0).await?)
    }
}

impl Database {
    /// The accounts whose badges have waited since before a moment, the longest first, at most so
    /// many.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn overdue_badges(&self, before: DateTime<Utc>, most: i64) -> Result<Vec<i32>> {
        let mut work = self.begin().await?;
        let list = "SELECT user_id FROM badge_dues WHERE since < $1 ORDER BY since LIMIT $2";
        let list = sqlx::query_scalar(list).bind(before).bind(most);
        Ok(list.fetch_all(&mut *work.0).await?)
    }

    /// Makes due, as no news, whoever brought watches of a title that changed since they were looked
    /// at, or tapped an episode of it whose leak was closed: at most so many titles, the longest changed
    /// first. Gives how many titles those were, and the accounts.
    ///
    /// The accounts are kept before the titles are done with, in a transaction of its own: nobody holds
    /// both, and one that stops in between is repeated.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn look_at_changed_titles(&self, most: i64) -> Result<(usize, Vec<i32>)> {
        let mut work = self.begin().await?;
        let list = "SELECT title_id, changed_at FROM title_fact_changes
            WHERE looked_at IS DISTINCT FROM changed_at ORDER BY changed_at LIMIT $1";
        let list = sqlx::query_as(list).bind(most);
        let changed: Vec<(i32, DateTime<Utc>)> = list.fetch_all(&mut *work.0).await?;
        if changed.is_empty() {
            return Ok((0, Vec::new()));
        }
        let (titles, moments): (Vec<i32>, Vec<DateTime<Utc>>) = changed.into_iter().unzip();
        let owners = sqlx::query_scalar(TO_LOOK_AT).bind(&titles);
        let owners: Vec<i32> = owners.fetch_all(&mut *work.0).await?;
        if !owners.is_empty() {
            // The accounts before their lines, in order, as in `0006_badge_dues.sql`.
            let hold = "SELECT id FROM users WHERE id = ANY($1) ORDER BY id FOR NO KEY UPDATE";
            let hold = sqlx::query(hold).bind(&owners);
            hold.execute(&mut *work.0).await?;
            let add = "INSERT INTO badge_dues (user_id, is_quiet)
                SELECT id, true FROM users WHERE id = ANY($1) ORDER BY id
                ON CONFLICT (user_id) DO UPDATE SET first_event = NULL, is_quiet = true";
            let add = sqlx::query(add).bind(&owners);
            add.execute(&mut *work.0).await?;
        }
        work.commit().await?;
        let mut work = self.begin().await?;
        let done = sqlx::query(LOOKED_AT).bind(&titles).bind(moments);
        done.execute(&mut *work.0).await?;
        work.commit().await?;
        Ok((titles.len(), owners))
    }
}
