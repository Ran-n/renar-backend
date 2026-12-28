/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:01:23.143859
+ Revised: 	2026/12/28 00:57:47.543321
*/

//! The dates of watches, which can be given or corrected. The newest watch decides two things:
//! when an entry was last watched, and which grade the entry or the episode carries. Both are
//! worked out from the rows again, never set to "now", so taking a watch away or grading one
//! never moves a series on the home page.
//!
//! Whoever changes a date holds the entry ([`Work::lock_entry`]) and has checked the date
//! itself (`renar_model_library::check_watched_at`).

use chrono::{DateTime, Utc};

use super::events::WatchEvent;
use super::moment::{Moment, Scope};
use crate::{Result, Work};

/// What became of a new date.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dating {
    /// It is written.
    Done,
    /// Nothing was watched that could be dated.
    NotWatched,
    /// It contradicts another watch, for this reason.
    Refused(&'static str),
}

const FIRST_AFTER_REWATCH: &str = "a first watch can't be later than one of its rewatches";
/// The refusal of a rewatch that is older than what it repeats.
pub const REWATCH_BEFORE_FIRST: &str = "a rewatch can't be before its first watch";

impl Work {
    async fn has_rewatch_before(
        &mut self,
        (entry, scope): (i32, Scope),
        at: DateTime<Utc>,
    ) -> Result<bool> {
        let (season, episode) = scope.numbers();
        let find = "SELECT EXISTS (SELECT FROM watch_events WHERE media_item_id = $1
            AND season IS NOT DISTINCT FROM $2 AND episode IS NOT DISTINCT FROM $3
            AND is_initial IS NOT TRUE AND watched_at < $4)";
        let find = sqlx::query_scalar(find)
            .bind(entry)
            .bind(season)
            .bind(episode)
            .bind(at);
        Ok(find.fetch_one(&mut *self.0).await?)
    }

    async fn date_row(&mut self, (entry, scope): (i32, Scope), moment: &Moment) -> Result<()> {
        let Scope::Episode(season, episode) = scope else {
            return Ok(());
        };
        let date = "UPDATE episode_watches SET watched_at = $4, utc_offset_minutes = $5,
                date_origin = $6::dateorigin
            WHERE media_item_id = $1 AND season = $2 AND episode = $3";
        let date = sqlx::query(date)
            .bind(entry)
            .bind(season)
            .bind(episode)
            .bind(moment.at)
            .bind(moment.utc_offset)
            .bind(moment.origin.name());
        date.execute(&mut *self.0).await?;
        Ok(())
    }

    /// Gives one event another date, with the clock and the source of it. Where it happened stays.
    ///
    /// # Errors
    ///
    /// When the database fails; so do all of this file.
    pub async fn date_one_event(&mut self, event: i64, moment: &Moment) -> Result<()> {
        let date = "UPDATE watch_events SET watched_at = $2, utc_offset_minutes = $3,
            date_origin = $4::dateorigin WHERE id = $1";
        let date = sqlx::query(date)
            .bind(event)
            .bind(moment.at)
            .bind(moment.utc_offset)
            .bind(moment.origin.name());
        date.execute(&mut *self.0).await?;
        Ok(())
    }

    async fn after_dating(&mut self, at: (i32, Scope)) -> Result<Dating> {
        self.refresh_last_watched(at.0).await?;
        self.sync_rating(at).await?;
        Ok(Dating::Done)
    }

    /// Dates the first watch of an episode: its row and its first event.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn set_first_watch(
        &mut self,
        (entry, (season, episode)): (i32, (i32, i32)),
        moment: &Moment,
    ) -> Result<Dating> {
        if self
            .episode_watch(entry, (season, episode))
            .await?
            .is_none()
        {
            return Ok(Dating::NotWatched);
        }
        let at = (entry, Scope::Episode(season, episode));
        let initial = self.initial_event(at).await?;
        if self.has_rewatch_before(at, moment.at).await? {
            return Ok(Dating::Refused(FIRST_AFTER_REWATCH));
        }
        self.date_row(at, moment).await?;
        if let Some(initial) = initial {
            self.date_one_event(initial.id, moment).await?;
        }
        self.after_dating(at).await
    }

    /// Dates one event of an entry. A first one dates its episode's row too.
    ///
    /// # Errors
    ///
    /// When the database fails.
    pub async fn set_event_date(
        &mut self,
        (entry, event): (i32, &WatchEvent),
        moment: &Moment,
    ) -> Result<Dating> {
        let scope = match (event.season, event.episode) {
            (Some(season), Some(episode)) => Scope::Episode(season, episode),
            _ => Scope::Whole,
        };
        let at = (entry, scope);
        if event.is_initial == Some(true) {
            if self.has_rewatch_before(at, moment.at).await? {
                return Ok(Dating::Refused(FIRST_AFTER_REWATCH));
            }
            self.date_row(at, moment).await?;
        } else if !self.is_after_first_watch(at, moment.at).await? {
            return Ok(Dating::Refused(REWATCH_BEFORE_FIRST));
        }
        self.date_one_event(event.id, moment).await?;
        self.after_dating(at).await
    }
}
