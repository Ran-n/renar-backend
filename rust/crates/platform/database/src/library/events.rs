/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:07:07.384409
+ Revised: 	2026/12/25 17:42:53.466246
*/

//! The times something was watched, one row each: the first time of an episode or of a whole
//! title, and every rewatch.

mod changes;
mod last_watched;

use chrono::{DateTime, Utc};

use super::moment::Scope;
use crate::{Result, Work};

/// One time something was watched.
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct WatchEvent {
    /// Its number.
    pub id: i32,
    /// The season; none for a whole title.
    pub season: Option<i32>,
    /// The episode.
    pub episode: Option<i32>,
    /// When.
    pub watched_at: DateTime<Utc>,
    /// The grade given to this time.
    pub rating: Option<i32>,
    /// Whether it was the first time; none or false marks a rewatch.
    pub is_initial: Option<bool>,
    /// The clock it was seen on.
    pub utc_offset_minutes: Option<i32>,
    /// Where the date comes from.
    pub date_origin: Option<String>,
    /// What it was watched on.
    pub screen: Option<String>,
    /// The service it came from.
    pub provider_id: Option<i32>,
}

/// The events of one scope of an entry, newest first, up to further conditions.
macro_rules! events_of {
    () => {
        "SELECT id, season, episode, watched_at, rating, is_initial,
            utc_offset_minutes::int AS utc_offset_minutes, date_origin::text AS date_origin, screen::text AS screen, provider_id
        FROM watch_events WHERE media_item_id = $1
            AND season IS NOT DISTINCT FROM $2::bigint::integer
            AND episode IS NOT DISTINCT FROM $3::bigint::integer"
    };
}

impl Work {
    async fn first_of_scope(
        &mut self,
        (entry, scope): (i32, Scope),
        which: &'static str,
    ) -> Result<Option<WatchEvent>> {
        let (season, episode) = scope.numbers();
        let found = sqlx::query_as(which)
            .bind(entry)
            .bind(season.map(i64::from))
            .bind(episode.map(i64::from));
        Ok(found.fetch_optional(&mut *self.0).await?)
    }

    /// The newest event of a scope: the one whose grade counts.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn latest_event(&mut self, at: (i32, Scope)) -> Result<Option<WatchEvent>> {
        let which = concat!(events_of!(), " ORDER BY watched_at DESC, id DESC LIMIT 1");
        self.first_of_scope(at, which).await
    }

    /// The newest rewatch of a scope.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn latest_rewatch(&mut self, at: (i32, Scope)) -> Result<Option<WatchEvent>> {
        let which = concat!(
            events_of!(),
            " AND is_initial IS NOT TRUE ORDER BY watched_at DESC, id DESC LIMIT 1"
        );
        self.first_of_scope(at, which).await
    }

    /// The event of the first watch of a scope, if it has one.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn initial_event(&mut self, at: (i32, Scope)) -> Result<Option<WatchEvent>> {
        let which = concat!(events_of!(), " AND is_initial IS TRUE ORDER BY id LIMIT 1");
        self.first_of_scope(at, which).await
    }

    /// An event of an entry by its number, as a request gave it.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn watch_event(&mut self, entry: i32, event: i64) -> Result<Option<WatchEvent>> {
        let find = "SELECT id, season, episode, watched_at, rating, is_initial,
                utc_offset_minutes::int AS utc_offset_minutes, date_origin::text AS date_origin, screen::text AS screen,
                provider_id
            FROM watch_events WHERE id = $2::bigint::integer AND media_item_id = $1";
        let find = sqlx::query_as(find).bind(entry).bind(event);
        Ok(find.fetch_optional(&mut *self.0).await?)
    }

    /// Gives the entry or the episode the grade of the newest watch that is left, or none. After
    /// a watch was taken away or dated anew.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn sync_rating(&mut self, at: (i32, Scope)) -> Result<()> {
        let rating = self.latest_event(at).await?.and_then(|event| event.rating);
        self.copy_grade(at, rating).await
    }

    /// Whether a rewatch at this moment comes after the first watch of what it repeats.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn is_after_first_watch(
        &mut self,
        (entry, scope): (i32, Scope),
        at: DateTime<Utc>,
    ) -> Result<bool> {
        let initial = self.initial_event((entry, scope)).await?;
        let first = match (initial, scope) {
            (Some(initial), _) => Some(initial.watched_at),
            (None, Scope::Whole) => None,
            (None, Scope::Episode(season, episode)) => {
                let row = self.episode_watch(entry, (season, episode)).await?;
                row.and_then(|row| row.watched_at)
            }
        };
        Ok(first.is_none_or(|first| at >= first))
    }

    /// A page of the events of a scope, newest first. `$2` and `$3` of a request may be any
    /// size.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of these.
    pub async fn watch_events(
        &mut self,
        entry: i32,
        (season, episode): (Option<i64>, Option<i64>),
        (limit, offset): (i64, i64),
    ) -> Result<Vec<WatchEvent>> {
        let which = concat!(
            events_of!(),
            " ORDER BY watched_at DESC, id DESC LIMIT $4 OFFSET $5"
        );
        let found = sqlx::query_as(which)
            .bind(entry)
            .bind(season)
            .bind(episode)
            .bind(limit)
            .bind(offset);
        Ok(found.fetch_all(&mut *self.0).await?)
    }

    /// The grade that the entry or the episode carries now.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn carried_rating(&mut self, (entry, scope): (i32, Scope)) -> Result<Option<i32>> {
        Ok(match scope {
            Scope::Whole => {
                let find = "SELECT rating FROM media_items WHERE id = $1";
                let find = sqlx::query_scalar(find).bind(entry);
                find.fetch_optional(&mut *self.0).await?.flatten()
            }
            Scope::Episode(season, episode) => {
                let watch = self.episode_watch(entry, (season, episode)).await?;
                watch.and_then(|watch| watch.rating)
            }
        })
    }
}
