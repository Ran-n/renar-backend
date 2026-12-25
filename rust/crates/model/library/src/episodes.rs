/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:01.814256
+ Revised: 	2026/12/25 16:38:35.297634
*/

//! Where someone is among the episodes of a series, and what comes next.

/// An episode of a series.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Episode {
    /// Its season.
    pub season: i32,
    /// Its number there.
    pub number: i32,
    /// Its name.
    pub name: Option<String>,
}

/// See the module.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Position<'a> {
    /// The episode they saw last, if it is known.
    pub current: Option<&'a Episode>,
    /// How many episodes its season has, as far as they are known.
    pub current_total: Option<usize>,
    /// The next one to see.
    pub next: Option<&'a Episode>,
    /// How many its season has.
    pub next_total: Option<usize>,
}

impl<'a> Position<'a> {
    /// The position of someone who saw this season and episode last, among the episodes in their
    /// order. Whoever is nowhere, or at an episode nobody knows, has the first one next.
    #[must_use]
    pub fn among(episodes: &'a [Episode], (season, number): (Option<i32>, Option<i32>)) -> Self {
        let total = |season: i32| {
            let count = episodes.iter().filter(|one| one.season == season).count();
            (count > 0).then_some(count)
        };
        let is_last_seen = |one: &Episode| Some(one.season) == season && Some(one.number) == number;
        let place = episodes.iter().position(is_last_seen);
        let next = episodes.get(place.map_or(0, |place| place + 1));
        Self {
            current: place.and_then(|place| episodes.get(place)),
            current_total: season.and_then(total),
            next,
            next_total: next.and_then(|next| total(next.season)),
        }
    }
}
