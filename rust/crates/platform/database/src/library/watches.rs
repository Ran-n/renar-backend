/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:06.198750
+ Revised: 	2026/12/29 19:45:26.756985
*/

//! What someone watched, and when.
//!
//! An episode that was watched has a row of its own (`episode_watches`). Every time something is
//! watched, an episode or a whole film or book, there is an event too (`watch_events`), the first
//! one marked as such: a rewatch is another event. The grade someone gives belongs to the newest
//! event; the entry and the episode's row carry a copy, which triggers add to everyone's average.

use chrono::{NaiveDate, Utc};
use renar_model_library::{Cause, Standing, Status, has_ended};

use super::Entry;
use super::moment::{Moment, Scope, WatchPlace};
use super::standing::Marked;
use crate::{Result, Work};

impl Work {
    /// Notes the first time something was watched as a whole.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn add_first_watch(&mut self, entry: i32, moment: &Moment) -> Result<()> {
        let add = "INSERT INTO watch_events (media_item_id, watched_at, utc_offset_minutes,
                date_origin, is_initial, screen, provider_id)
            VALUES ($1, $2, $3, $4::dateorigin, true, $5::watchscreen, $6)";
        let add = sqlx::query(add)
            .bind(entry)
            .bind(moment.at)
            .bind(moment.utc_offset)
            .bind(moment.origin.name())
            .bind(&moment.place.screen)
            .bind(moment.place.provider_id);
        add.execute(&mut *self.0).await?;
        Ok(())
    }

    /// Turns the event that holds only the grade of a film or book ([`Work::grade`]) into its first
    /// watch, which keeps the grade. Call it once the entry has the status that says it was watched.
    ///
    /// Such an event says nothing of where its date comes from. Neither do the watches from before that
    /// was kept, but their entry was being watched or finished at some time since it was last planned.
    /// Those stay as they are.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn watch_what_was_graded(&mut self, entry: i32, moment: &Moment) -> Result<()> {
        let turn = "UPDATE watch_events SET watched_at = $2, utc_offset_minutes = $3,
                date_origin = $4::dateorigin, screen = $5::watchscreen, provider_id = $6
            WHERE media_item_id = $1 AND season IS NULL AND episode IS NULL
                AND is_initial AND date_origin IS NULL
                AND NOT EXISTS (SELECT FROM status_changes WHERE media_item_id = $1
                    AND status IN ('watching', 'completed')
                    AND id < (SELECT max(id) FROM status_changes WHERE media_item_id = $1)
                    AND id > coalesce((SELECT max(id) FROM status_changes
                        WHERE media_item_id = $1 AND status = 'want_to_watch'), 0))";
        let turn = sqlx::query(turn)
            .bind(entry)
            .bind(moment.at)
            .bind(moment.utc_offset)
            .bind(moment.origin.name())
            .bind(&moment.place.screen)
            .bind(moment.place.provider_id);
        turn.execute(&mut *self.0).await?;
        Ok(())
    }

    /// Marks episodes as watched, each with its first event. Those that were already stay as they
    /// are. Whoever calls it holds the entry ([`Work::lock_entry`]), and then brings it up to date
    /// ([`Work::follow_watches`]).
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn mark_episodes(
        &mut self,
        entry: i32,
        (episodes, moment): (&[(i32, i32)], &Moment),
    ) -> Result<()> {
        let (seasons, numbers): (Vec<i32>, Vec<i32>) = episodes.iter().copied().unzip();
        let mark = "WITH fresh AS (
                INSERT INTO episode_watches (media_item_id, season, episode, watched_at,
                    utc_offset_minutes, date_origin, screen, provider_id)
                SELECT $1, season, number, $4, $5, $6::dateorigin, $7::watchscreen, $8
                FROM (SELECT DISTINCT season, number
                    FROM unnest($2::int[], $3::int[]) AS given (season, number)) AS wanted
                WHERE NOT EXISTS (SELECT FROM episode_watches AS known
                    WHERE known.media_item_id = $1 AND known.season = wanted.season
                        AND known.episode = wanted.number)
                ORDER BY season, number
                RETURNING season, episode)
            INSERT INTO watch_events (media_item_id, season, episode, watched_at,
                utc_offset_minutes, date_origin, is_initial, screen, provider_id)
            SELECT $1, season, episode, $4, $5, $6::dateorigin, true, $7::watchscreen, $8
            FROM fresh ORDER BY season, episode";
        let mark = sqlx::query(mark)
            .bind(entry)
            .bind(seasons)
            .bind(numbers)
            .bind(moment.at)
            .bind(moment.utc_offset)
            .bind(moment.origin.name())
            .bind(&moment.place.screen)
            .bind(moment.place.provider_id);
        mark.execute(&mut *self.0).await?;
        Ok(())
    }

    /// Where an entry was last watched, as far as anyone said: a new watch is taken to be there
    /// too. Of an episode and an event of one moment the episode counts.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn last_place(&mut self, entry: i32) -> Result<WatchPlace> {
        let find = "SELECT screen::text AS screen, provider_id FROM (
                SELECT screen, provider_id, watched_at, 0 AS kind, id FROM episode_watches
                    WHERE media_item_id = $1
                UNION ALL SELECT screen, provider_id, watched_at, 1, id FROM watch_events
                    WHERE media_item_id = $1) AS watches
            WHERE screen IS NOT NULL OR provider_id IS NOT NULL
            ORDER BY watched_at DESC, kind, id DESC LIMIT 1";
        let find = sqlx::query_as(find).bind(entry);
        let found: Option<WatchPlace> = find.fetch_optional(&mut *self.0).await?;
        Ok(found.unwrap_or_default())
    }

    /// Writes a grade down: on the newest event of what was graded, and on its copy. Something
    /// graded before it was ever marked as watched gets its first event so.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn grade(&mut self, (entry, scope): (i32, Scope), rating: Option<i32>) -> Result<()> {
        let (season, episode) = scope.numbers();
        let write = "UPDATE watch_events SET rating = $4 WHERE id = (
            SELECT id FROM watch_events WHERE media_item_id = $1
                AND season IS NOT DISTINCT FROM $2 AND episode IS NOT DISTINCT FROM $3
            ORDER BY watched_at DESC, id DESC LIMIT 1)";
        let write = sqlx::query(write)
            .bind(entry)
            .bind(season)
            .bind(episode)
            .bind(rating);
        let written = write.execute(&mut *self.0).await?.rows_affected();
        if written == 0 {
            if rating.is_none() {
                return Ok(());
            }
            let add = "INSERT INTO watch_events
                    (media_item_id, season, episode, watched_at, rating, is_initial)
                VALUES ($1, $2, $3, $5, $4, true)";
            let add = sqlx::query(add)
                .bind(entry)
                .bind(season)
                .bind(episode)
                .bind(rating)
                .bind(Utc::now());
            add.execute(&mut *self.0).await?;
        }
        self.copy_grade((entry, scope), rating).await
    }

    /// Gives the entry or the episode a copy of a grade, or takes it off.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn copy_grade(
        &mut self,
        (entry, scope): (i32, Scope),
        rating: Option<i32>,
    ) -> Result<()> {
        let copy = match scope {
            Scope::Whole => sqlx::query(
                "UPDATE media_items SET rating = $2, updated_at = $3
                    WHERE id = $1 AND rating IS DISTINCT FROM $2",
            )
            .bind(entry)
            .bind(rating)
            .bind(Utc::now()),
            Scope::Episode(season, episode) => sqlx::query(
                "UPDATE episode_watches SET rating = $2
                WHERE media_item_id = $1 AND season = $3 AND episode = $4",
            )
            .bind(entry)
            .bind(rating)
            .bind(season)
            .bind(episode),
        };
        copy.execute(&mut *self.0).await?;
        Ok(())
    }

    /// The status that fits an entry with these marks. What was finished and waits for its episodes stays
    /// so, whichever of them its owner marks meanwhile.
    async fn followed_status(
        &mut self,
        (entry, marked): (&Entry, Marked),
        (cause, today): (Cause, NaiveDate),
    ) -> Result<Status> {
        let owner = Some(entry.user_id);
        let shown = self.shown_episodes((entry.title.id, owner), today).await?;
        let standing = Standing {
            status: entry.status,
            watched: marked.watched,
            specials: marked.specials,
            unlisted: marked.unlisted,
            total: shown.or(entry.title.total_episodes),
            is_airing: !has_ended(entry.title.show_status.as_deref()),
        };
        let is_kept = (entry.status, cause) == (Status::Completed, Cause::Marking)
            && !standing.has_seen_all(cause)
            && self.late_seasons(entry.id).await?.is_some();
        if is_kept {
            return Ok(entry.status);
        }
        Ok(standing.settled(cause))
    }

    /// Brings an entry up to date with the episodes that are marked, after they changed: how many
    /// there are, where its owner is, when they last watched, and its status. Not for an entry
    /// whose progress its owner typed in without marking any: this would forget it.
    ///
    /// `today` is the day it is for whoever changed them ([`Moment::day`]): what they may mark by it
    /// has to count as something to see too.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn follow_watches(
        &mut self,
        entry: &Entry,
        (cause, today): (Cause, NaiveDate),
    ) -> Result<()> {
        let marked = self.marked(entry.id, today).await?;
        let status = self
            .followed_status((entry, marked), (cause, today))
            .await?;
        let write = "UPDATE media_items SET episodes_watched = $2, status = $3::watchstatus,
                current_season = last.season, current_episode = last.episode,
                last_watched_at = last.at,
                updated_at = CASE WHEN (episodes_watched, status, current_season, current_episode,
                        last_watched_at) IS DISTINCT FROM
                    ($2, $3::watchstatus, last.season, last.episode, last.at)
                    THEN $4 ELSE updated_at END
            FROM (SELECT season, episode, greatest(
                    (SELECT max(watched_at) FROM episode_watches WHERE media_item_id = $1),
                    (SELECT max(watched_at) FROM watch_events WHERE media_item_id = $1)) AS at
                FROM (SELECT 1) AS one LEFT JOIN LATERAL (SELECT season, episode FROM episode_watches
                    WHERE media_item_id = $1 ORDER BY season DESC, episode DESC LIMIT 1) AS top
                    ON true) AS last
            WHERE id = $1";
        let write = sqlx::query(write)
            .bind(entry.id)
            .bind(marked.watched)
            .bind(status.name())
            .bind(Utc::now());
        write.execute(&mut *self.0).await?;
        self.keep_shown_status(entry).await
    }
}
