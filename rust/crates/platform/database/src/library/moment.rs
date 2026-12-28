/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:31:07.001719
+ Revised: 	2026/12/28 08:29:12.998723
*/

//! What was watched, when and where: what `watches.rs` writes down.

use chrono::{DateTime, NaiveDate, Utc};
use renar_model_library::latest_day;
use sqlx::FromRow;

/// What was watched: an episode, or the whole of a title.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// The whole.
    Whole,
    /// The season and the episode.
    Episode(i32, i32),
}

impl Scope {
    pub(super) const fn numbers(self) -> (Option<i32>, Option<i32>) {
        match self {
            Self::Whole => (None, None),
            Self::Episode(season, episode) => (Some(season), Some(episode)),
        }
    }
}

/// Where the date of a watch comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    /// Marked at that moment.
    Marked,
    /// Marked together with others.
    Bulk,
    /// Given by its owner.
    Edited,
    /// From an import that knew it.
    Imported,
    /// From an import that didn't.
    Assumed,
}

impl Origin {
    /// The origin of this name. None when there is none.
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        let every = [
            Self::Marked,
            Self::Bulk,
            Self::Edited,
            Self::Imported,
            Self::Assumed,
        ];
        every.into_iter().find(|origin| origin.name() == name)
    }

    /// Its name in the database and in an export.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Marked => "marked",
            Self::Bulk => "bulk",
            Self::Edited => "edited",
            Self::Imported => "imported",
            Self::Assumed => "assumed",
        }
    }
}

/// Where something was watched. Either part may be unknown.
#[derive(Debug, Clone, Default, PartialEq, Eq, FromRow)]
pub struct WatchPlace {
    /// On what: `tv`, `phone`…
    pub screen: Option<String>,
    /// The service it came from.
    pub provider_id: Option<i32>,
}

/// When and where something was watched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Moment {
    /// When.
    pub at: DateTime<Utc>,
    /// How far the clock there was from UTC, in minutes, if that is known.
    pub utc_offset: Option<i32>,
    /// Where the date comes from.
    pub origin: Origin,
    /// Where.
    pub place: WatchPlace,
}

impl Moment {
    /// This moment.
    #[must_use]
    pub fn now(utc_offset: Option<i32>) -> Self {
        Self {
            at: Utc::now(),
            utc_offset,
            origin: Origin::Marked,
            place: WatchPlace::default(),
        }
    }

    /// The last day of which an episode was out then for whoever watched ([`latest_day`]).
    #[must_use]
    pub fn day(&self) -> NaiveDate {
        latest_day(self.at, self.utc_offset)
    }
}
