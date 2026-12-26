/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:01.814256
+ Revised: 	2026/12/26 19:24:45.341898
*/

//! Where someone is among the episodes of a series, what comes next and how many are left.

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

/// See the module.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Position<'a> {
    /// The episode they saw last, if it is known.
    pub current: Option<&'a Episode>,
    /// How many episodes of its season were shown, and never fewer than there are up to it: it may
    /// have been seen before its day.
    pub current_total: Option<usize>,
    /// The next one to see.
    pub next: Option<&'a Episode>,
    /// The same of its season: it may be still to come.
    pub next_total: Option<usize>,
}

impl<'a> Position<'a> {
    /// The position of someone who saw this season and episode last, among the episodes in their
    /// order. Whoever is nowhere, or at an episode nobody knows, has the first one next.
    #[must_use]
    pub fn among(
        episodes: &'a [Episode],
        (season, number): (Option<i32>, Option<i32>),
        today: NaiveDate,
    ) -> Self {
        let total = |season: i32, number: Option<i32>| {
            let count = |is_counted: &dyn Fn(&Episode) -> bool| {
                let of_season = episodes.iter().filter(|one| one.season == season);
                of_season.filter(|one| is_counted(one)).count()
            };
            let aired = count(&|one| one.air_date.is_some_and(|day| day <= today));
            let reached = count(&|one| number.is_some_and(|number| one.number <= number));
            Some(aired.max(reached)).filter(|count| *count > 0)
        };
        let is_last_seen = |one: &Episode| Some(one.season) == season && Some(one.number) == number;
        let place = episodes.iter().position(is_last_seen);
        let next = episodes.get(place.map_or(0, |place| place + 1));
        Self {
            current: place.and_then(|place| episodes.get(place)),
            current_total: season.and_then(|season| total(season, number)),
            next,
            next_total: next.and_then(|next| total(next.season, Some(next.number))),
        }
    }
}
