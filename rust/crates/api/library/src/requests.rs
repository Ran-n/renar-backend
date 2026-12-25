/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:09:57.644326
+ Revised: 	2026/12/25 17:09:57.644326
*/

//! What several routes read from a request: the date of a watch, the episode it is about.

use axum::http::StatusCode;
use chrono::{DateTime, Utc};
use renar_api_shared::{ApiError, Fields, Problem, Rule, Whole, WrittenMoment};
use renar_model_library::check_watched_at;
use renar_platform_database::library::{Moment, Origin, Scope};
use serde_json::Value;

use crate::owned::number;

/// The largest number of a season or an episode.
pub const LARGEST: i64 = i32::MAX as i64;
/// The furthest a clock is from UTC, in minutes.
pub const FURTHEST_OFFSET: i64 = 840;

/// A moment that says how far its clock is from UTC.
pub struct Aware;

impl Rule for Aware {
    type Out = DateTime<Utc>;

    fn read(&self, given: &Value) -> Result<DateTime<Utc>, Vec<Problem>> {
        let written = WrittenMoment.read(given)?;
        if written.offset.is_none() {
            let msg = "Input should have timezone info";
            return Err(vec![Problem::new("timezone_aware", msg, given.clone())]);
        }
        Ok(written.utc())
    }
}

/// The date a request gives a watch it makes, if it gives one.
#[derive(Debug, Clone, Copy, Default)]
pub struct WatchDate {
    at: Option<DateTime<Utc>>,
    offset: Option<i32>,
}

/// The `utc_offset_minutes` of a body.
pub fn offset_field(fields: &mut Fields) -> Option<i32> {
    let rule = Whole::between(-FURTHEST_OFFSET, FURTHEST_OFFSET);
    fields.optional("utc_offset_minutes", &rule).map(number)
}

impl WatchDate {
    pub fn read(fields: &mut Fields) -> Self {
        Self {
            at: fields.optional("watched_at", &Aware),
            offset: offset_field(fields),
        }
    }

    /// The moment of the watch: the date given, else now. The body's clock counts before the
    /// header's.
    ///
    /// # Errors
    ///
    /// When the date can't be that of a watch.
    pub fn moment(self, header: Option<i32>, origin: Origin) -> Result<Moment, ApiError> {
        let now = Moment::now(header);
        let Some(at) = self.at else {
            return Ok(Moment { origin, ..now });
        };
        check(at)?;
        Ok(Moment {
            at,
            utc_offset: self.offset.or(header),
            origin: Origin::Edited,
            ..now
        })
    }
}

/// Refuses a date that can't be that of a watch.
pub fn check(at: DateTime<Utc>) -> Result<(), ApiError> {
    check_watched_at(at, Utc::now())
        .map_err(|why| ApiError::Refused(StatusCode::UNPROCESSABLE_ENTITY, why))
}

/// A refusal of what a request asks.
pub const fn unprocessable(why: &'static str) -> ApiError {
    ApiError::Refused(StatusCode::UNPROCESSABLE_ENTITY, why)
}

/// The `season` and `episode` of a body or a query that may name neither.
#[derive(Debug, Clone, Copy)]
pub struct Named {
    season: Option<i64>,
    episode: Option<i64>,
}

impl Named {
    /// Reads them; neither may be larger than `most`.
    pub fn read(fields: &mut Fields, most: i64) -> Self {
        let rule = Whole::between(0, most);
        Self {
            season: fields.optional("season", &rule),
            episode: fields.optional("episode", &rule),
        }
    }

    /// The two as sent, both or neither.
    ///
    /// # Errors
    ///
    /// When only one is given.
    pub fn both(self) -> Result<(Option<i64>, Option<i64>), ApiError> {
        if self.season.is_some() != self.episode.is_some() {
            return Err(unprocessable("season and episode must be given together"));
        }
        Ok((self.season, self.episode))
    }

    /// What they name: an episode, or with neither the whole title.
    ///
    /// # Errors
    ///
    /// When only one is given.
    pub fn scope(self) -> Result<Scope, ApiError> {
        Ok(match self.both()? {
            (Some(season), Some(episode)) => Scope::Episode(number(season), number(episode)),
            _ => Scope::Whole,
        })
    }
}
