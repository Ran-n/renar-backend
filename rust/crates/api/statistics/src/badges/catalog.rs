/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 17:06:17.542932
+ Revised: 	2026/12/29 17:07:23.540956
*/

//! Every badge there is: its code, what it is about, and the count each of its levels needs.
//!
//! The ladder has eleven levels: Unranked, Wood, Iron, Bronze, Silver, Gold, Platinum, Emerald, Ruby,
//! Diamond and a last one that is secret. Nobody hears of that one until they have earned it, so what
//! is told to somebody goes through [`Badge::levels_for`]. The rules behind the numbers are in
//! `docs/badges-and-wrapped.md`.

const DAYS_PER_YEAR: i32 = 365;
/// The last level, which is secret.
pub const SECRET: i32 = 11;
/// The highest that everybody may know of.
pub const LAST_KNOWN: i32 = SECRET - 1;
/// From Silver up, earning a level shows the full-screen card.
const FIRST_CARD: i32 = 5;

/// One badge. The daily streak's tiers are its days, and go on after its last level. The tier of a whole year is
/// the year, and its threshold the months it needs.
#[derive(Debug, PartialEq, Eq)]
pub struct Badge {
    /// Its name in the database and in answers.
    pub code: &'static str,
    /// What one award is about: `title` or `none`.
    pub subject: &'static str,
    /// The count each level needs, lowest first.
    pub thresholds: &'static [i32],
    /// Within how many days each level has to be reached. Empty when it doesn't matter.
    pub days: &'static [i32],
}

/// Whose watches count.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// Those tapped in Renar, and those brought from elsewhere.
    Any,
    /// Only those tapped in Renar.
    Taps,
}

/// Which levels somebody may know of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Known {
    /// Those that everybody may.
    Open,
    /// The secret one too: they have earned it with some badge.
    Every,
}

/// Which watches a count is made of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Basis {
    /// Only those within so many days, if it matters.
    pub days: Option<i32>,
    /// Where they come from.
    pub source: Source,
}

/// One level of a ladder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Level {
    /// What it is stored as: its place, or the days of a streak.
    pub tier: i32,
    /// The count it needs.
    pub needed: i32,
    /// Of what.
    pub basis: Basis,
}

const fn badge(code: &'static str, subject: &'static str, thresholds: &'static [i32]) -> Badge {
    Badge {
        code,
        subject,
        thresholds,
        days: &[],
    }
}

pub const ON_AIR: Badge = badge("on_air", "title", &[1, 2, 3, 5, 8, 13, 21, 34, 55, 89, 144]);
pub const BINGE: Badge = Badge {
    days: &[1, 1, 1, 1, 1, 3, 5, 10, 14, 21, 30],
    ..badge(
        "binge",
        "title",
        &[2, 3, 5, 8, 13, 21, 34, 55, 89, 144, 233],
    )
};
pub const PREMIERE_NIGHT: Badge = badge(
    "premiere_night",
    "none",
    &[2, 3, 5, 11, 17, 29, 41, 59, 73, 101, 127],
);
pub const FINALE: Badge = badge("finale", "none", &[2, 3, 5, 7, 11, 13, 19, 29, 37, 43, 53]);
/// Episodes that leaked, watched before they were to air.
pub const TIME_TRAVELLER: Badge = badge(
    "time_traveller",
    "none",
    &[1, 2, 3, 5, 8, 13, 21, 34, 55, 89, 144],
);
/// Those of them watched right after they leaked.
pub const FRESH_FROM_THE_FUTURE: Badge = badge(
    "fresh_from_the_future",
    "none",
    &[1, 2, 3, 5, 8, 13, 21, 34, 55, 89, 144],
);
pub const DAILY_STREAK: Badge = badge(
    "daily_streak",
    "none",
    &[3, 7, 14, 30, 60, 100, 200, 365, 730, 1095, 1825],
);
pub const YEAR: Badge = badge("year", "none", &[12]);

/// All of them, in the order they are told.
pub const CATALOG: [Badge; 8] = [
    ON_AIR,
    BINGE,
    PREMIERE_NIGHT,
    FINALE,
    TIME_TRAVELLER,
    FRESH_FROM_THE_FUTURE,
    DAILY_STREAK,
    YEAR,
];

/// The badge of a code.
pub fn by_code(code: &str) -> Option<&'static Badge> {
    CATALOG.iter().find(|badge| badge.code == code)
}

/// The codes of those with levels, of which one is better than another.
pub fn ranked() -> Vec<&'static str> {
    let ranked = CATALOG.iter().filter(|badge| !badge.is_year());
    ranked.map(|badge| badge.code).collect()
}

/// The lowest tier of each badge that only the secret level has.
pub fn secrets() -> Vec<(&'static str, i32)> {
    let of = |badge: &'static Badge| {
        let level = badge.levels().find(|level| badge.is_secret(level.tier))?;
        Some((badge.code, level.tier))
    };
    CATALOG.iter().filter_map(of).collect()
}

/// The days of the streak's milestones, without end: those of its levels, then every full year.
pub fn streak_milestones() -> impl Iterator<Item = i32> {
    let last = DAILY_STREAK.thresholds.last().copied().unwrap_or_default();
    let years = (last / DAYS_PER_YEAR + 1..).map(|year| year.saturating_mul(DAYS_PER_YEAR));
    DAILY_STREAK.thresholds.iter().copied().chain(years)
}

impl Badge {
    /// Whether it is the daily streak.
    pub(super) fn is_streak(&self) -> bool {
        self.code == DAILY_STREAK.code
    }

    /// Whether it is the one of a whole year.
    pub(super) fn is_year(&self) -> bool {
        self.code == YEAR.code
    }

    /// Whether each show has its own.
    pub(super) fn is_of_title(&self) -> bool {
        self.subject == "title"
    }

    /// The level of a tier, from 1 to 11. None for a year, which has none, and for a tier there isn't.
    pub(super) fn rank(&self, tier: i32) -> Option<i32> {
        if self.is_year() {
            return None;
        }
        if self.is_streak() {
            let reached = self.thresholds.iter().filter(|days| **days <= tier);
            return i32::try_from(reached.count()).ok().map(|rank| rank.max(1));
        }
        let is_known = self.needed(tier).is_some();
        is_known.then_some(tier)
    }

    fn is_secret(&self, tier: i32) -> bool {
        self.rank(tier) == Some(SECRET)
    }

    /// The counts and the days of the levels that everybody may know of.
    pub(super) fn shown(&self) -> (&'static [i32], &'static [i32]) {
        let known = usize::try_from(LAST_KNOWN).unwrap_or_default();
        let first = |all: &'static [i32]| all.get(..known).unwrap_or(all);
        (first(self.thresholds), first(self.days))
    }

    /// Every level, lowest first; without end for the streak. A year has none: no count reaches one,
    /// it has to end. The last level is for what was tapped here alone.
    pub(super) fn levels(&self) -> Box<dyn Iterator<Item = Level> + Send> {
        if self.is_year() {
            return Box::new(std::iter::empty());
        }
        if self.is_streak() {
            let basis = Basis {
                days: None,
                source: Source::Taps,
            };
            return Box::new(streak_milestones().map(move |days| Level {
                tier: days,
                needed: days,
                basis,
            }));
        }
        let days = self.days.iter().copied().map(Some);
        let days = days.chain(std::iter::repeat(None));
        let counts = (1..).zip(self.thresholds).zip(days);
        let level = |((tier, needed), days): ((i32, &i32), Option<i32>)| {
            let source = if days.is_some() || tier == SECRET {
                Source::Taps
            } else {
                Source::Any
            };
            Level {
                tier,
                needed: *needed,
                basis: Basis { days, source },
            }
        };
        Box::new(counts.map(level))
    }

    /// The levels somebody may know of.
    pub(super) fn levels_for(&self, known: Known) -> impl Iterator<Item = Level> {
        let is_known = move |level: &Level| known == Known::Every || !self.is_secret(level.tier);
        self.levels().take_while(is_known)
    }

    /// The level of a tier.
    pub(super) fn level(&self, tier: i32) -> Option<Level> {
        self.levels()
            .take(self.thresholds.len())
            .find(|level| level.tier == tier)
    }

    /// The highest level that a show with so many regular episodes has enough for; 0 for none.
    pub(super) fn top_for(&self, episodes: i32) -> i32 {
        let enough = self.levels().take_while(|level| level.needed <= episodes);
        enough.last().map_or(0, |level| level.tier)
    }

    /// The count that earned a tier; `None` for a tier it doesn't have.
    pub(super) fn needed(&self, tier: i32) -> Option<i32> {
        if self.is_streak() {
            return Some(tier);
        }
        if self.is_year() {
            return self.thresholds.first().copied();
        }
        let place = usize::try_from(tier.checked_sub(1)?).ok()?;
        self.thresholds.get(place).copied()
    }

    /// Whether earning a tier shows the full-screen card. A low level is told only by its
    /// notification.
    pub(super) fn opens_card(&self, tier: i32) -> bool {
        self.rank(tier).is_none_or(|rank| rank >= FIRST_CARD)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::{BINGE, CATALOG, DAILY_STREAK, Known, ON_AIR, SECRET, YEAR, secrets};

    #[test]
    fn every_code_is_its_own_and_every_ladder_climbs() {
        let codes: HashSet<_> = CATALOG.iter().map(|badge| badge.code).collect();
        assert_eq!(codes.len(), CATALOG.len());
        for badge in CATALOG.iter().filter(|badge| !badge.is_year()) {
            assert_eq!(badge.thresholds.len(), 11, "{}", badge.code);
            assert!(badge.thresholds.is_sorted_by(|one, next| one < next));
            assert!(badge.days.is_sorted() && [0, 11].contains(&badge.days.len()));
        }
        assert_eq!((YEAR.needed(2026), YEAR.levels().count()), (Some(12), 0));
        assert!(YEAR.opens_card(2026) && YEAR.rank(2026).is_none());
        let known = [0, 1, 11, 12].map(|tier| BINGE.needed(tier));
        assert_eq!(known, [None, Some(2), Some(233), None]);
        assert_eq!([4, 5].map(|tier| BINGE.opens_card(tier)), [false, true]);
    }

    #[test]
    fn the_streak_has_the_same_levels_and_goes_on_every_year() {
        let after = DAILY_STREAK.levels().skip(9).map(|level| level.tier);
        assert_eq!(after.take(4).collect::<Vec<_>>(), [1095, 1825, 2190, 2555]);
        let ranks = [3, 7, 30, 1095, 1460, 1825, 3650].map(|days| DAILY_STREAK.rank(days));
        assert_eq!(ranks, [1, 2, 4, 10, 10, 11, 11].map(Some));
        assert_eq!(
            [30, 60].map(|days| DAILY_STREAK.opens_card(days)),
            [false, true]
        );
    }

    #[test]
    fn nobody_hears_of_the_last_level_before_they_have_it() {
        for badge in &CATALOG {
            let (counts, days) = badge.shown();
            assert!(counts.len() < 11 && days.len() < 11, "{}", badge.code);
            assert!(
                badge.levels_for(Known::Open).count() <= 10,
                "{}",
                badge.code
            );
        }
        assert_eq!(ON_AIR.levels_for(Known::Every).count(), 11);
        assert_eq!(secrets().len(), 7);
        assert!(secrets().contains(&("daily_streak", 1825)));
        assert!(secrets().contains(&("binge", SECRET)));
    }

    /// The examples of the owner: a show's own length says how far its badge goes.
    #[test]
    fn a_show_goes_as_high_as_it_has_episodes() {
        let tops = [0, 1, 7, 10, 20, 144, 900].map(|episodes| ON_AIR.top_for(episodes));
        assert_eq!(tops, [0, 1, 4, 5, 6, 11, 11]);
        assert_eq!(
            [1, 20, 21].map(|episodes| BINGE.top_for(episodes)),
            [0, 5, 6]
        );
    }
}
