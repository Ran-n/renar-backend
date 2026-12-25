/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:07:07.384409
+ Revised: 	2026/12/25 17:07:07.384409
*/

//! The times something was watched, one row each: the first time of an episode or of a whole
//! title, and every rewatch.

use chrono::{DateTime, Utc};
use renar_model_titles::Kind;

use super::Entry;
use super::moment::{Moment, Scope, WatchPlace};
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

    /// The date of the newest watch of an entry, episode or whole.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn newest_watch_at(&mut self, entry: i32) -> Result<Option<DateTime<Utc>>> {
        let find = "SELECT greatest(
            (SELECT max(watched_at) FROM episode_watches WHERE media_item_id = $1),
            (SELECT max(watched_at) FROM watch_events WHERE media_item_id = $1))";
        let find = sqlx::query_scalar(find).bind(entry);
        Ok(find.fetch_one(&mut *self.0).await?)
    }

    async fn stamp_last_watched(&mut self, entry: i32, at: Option<DateTime<Utc>>) -> Result<()> {
        let stamp = "UPDATE media_items SET last_watched_at = $2, updated_at = $3
            WHERE id = $1 AND last_watched_at IS DISTINCT FROM $2";
        let stamp = sqlx::query(stamp).bind(entry).bind(at).bind(Utc::now());
        stamp.execute(&mut *self.0).await?;
        Ok(())
    }

    /// Sets when an entry was last watched to its newest watch. One with no watch at all, such as
    /// a series whose progress was typed in, keeps what it has.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn refresh_last_watched(&mut self, entry: i32) -> Result<()> {
        match self.newest_watch_at(entry).await? {
            Some(newest) => self.stamp_last_watched(entry, Some(newest)).await,
            None => Ok(()),
        }
    }

    /// The same after a watch was taken away: with none left the date goes, so the diary keeps no
    /// watch that isn't there. A series with episodes counted but none marked keeps it: it dates
    /// that count.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn reset_last_watched(&mut self, entry: &Entry) -> Result<()> {
        let newest = self.newest_watch_at(entry.id).await?;
        let is_typed_in = entry.title.kind == Kind::Series && entry.episodes_watched != 0;
        if newest.is_none() && is_typed_in {
            return Ok(());
        }
        self.stamp_last_watched(entry.id, newest).await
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

    /// Notes that something was watched again.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn add_rewatch(
        &mut self,
        (entry, scope): (i32, Scope),
        moment: &Moment,
    ) -> Result<()> {
        let (season, episode) = scope.numbers();
        let add = "INSERT INTO watch_events (media_item_id, season, episode, watched_at,
                utc_offset_minutes, date_origin, screen, provider_id)
            VALUES ($1, $2, $3, $4, $5, $6::dateorigin, $7::watchscreen, $8)";
        let add = sqlx::query(add)
            .bind(entry)
            .bind(season)
            .bind(episode)
            .bind(moment.at)
            .bind(moment.utc_offset)
            .bind(moment.origin.name())
            .bind(&moment.place.screen)
            .bind(moment.place.provider_id);
        add.execute(&mut *self.0).await?;
        Ok(())
    }

    /// Takes one event away.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn delete_event(&mut self, event: i32) -> Result<()> {
        let delete = sqlx::query("DELETE FROM watch_events WHERE id = $1").bind(event);
        delete.execute(&mut *self.0).await?;
        Ok(())
    }

    /// Gives one event another grade, or none.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn set_event_rating(&mut self, event: i32, rating: Option<i32>) -> Result<()> {
        let set = "UPDATE watch_events SET rating = $2 WHERE id = $1";
        let set = sqlx::query(set).bind(event).bind(rating);
        set.execute(&mut *self.0).await?;
        Ok(())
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

    /// Writes where an episode was first watched on its mark.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn set_episode_place(
        &mut self,
        entry: i32,
        ((season, episode), place): ((i32, i32), &WatchPlace),
    ) -> Result<()> {
        let set = "UPDATE episode_watches SET screen = $4::watchscreen, provider_id = $5
            WHERE media_item_id = $1 AND season = $2 AND episode = $3";
        let set = sqlx::query(set)
            .bind(entry)
            .bind(season)
            .bind(episode)
            .bind(&place.screen)
            .bind(place.provider_id);
        set.execute(&mut *self.0).await?;
        Ok(())
    }

    /// Writes where one time of watching happened.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn set_event_place(&mut self, event: i32, place: &WatchPlace) -> Result<()> {
        let set = "UPDATE watch_events SET screen = $2::watchscreen, provider_id = $3
            WHERE id = $1";
        let set = sqlx::query(set)
            .bind(event)
            .bind(&place.screen)
            .bind(place.provider_id);
        set.execute(&mut *self.0).await?;
        Ok(())
    }
}
