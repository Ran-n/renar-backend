/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:01.814256
+ Revised: 	2026/12/27 18:12:53.652700
*/

//! The episodes of a series, and how many of them are left to someone.

use chrono::NaiveDate;

use crate::Status;

/// An episode of a series.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Episode {
    /// Its season.
    pub season: i32,
    /// Its number there.
    pub number: i32,
    /// Its name.
    pub name: Option<String>,
    /// The day it was or will be shown, if that is known.
    pub air_date: Option<NaiveDate>,
}

/// The regular episodes of a series, without its specials, for someone who has it. Neither is
/// known of a film, a book or a series whose episodes aren't known.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EpisodeCounts {
    /// How many were shown by today.
    pub aired: Option<i32>,
    /// How many of those they haven't seen.
    pub left: Option<i32>,
}

impl EpisodeCounts {
    /// For someone at this status who saw so many regular episodes. Nothing is left of what is
    /// finished, though its episodes may not have been marked one by one. A count made by hand can
    /// be lower than the specials seen, or higher than what was shown.
    #[must_use]
    pub fn of(status: Status, aired: i32, watched: i32) -> Self {
        let left = match status {
            Status::Completed => 0,
            _ => aired.saturating_sub(watched.max(0)).max(0),
        };
        Self {
            aired: Some(aired),
            left: Some(left),
        }
    }
}
